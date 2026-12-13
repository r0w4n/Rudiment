//! Pure musical domain model for Rudiment. This crate deliberately has no web/UI dependencies.

use midly::{Format, MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use thiserror::Error;

pub mod adaptive;
pub mod dynamics;
pub mod learning;
pub mod precision;

pub const SCORING_VERSION: &str = "v4";
pub const SCORING_INVALID_HIT_PENALTY: f64 = 50.0;
pub const SCORING_LOCAL_WORK_LIMIT: usize = 16_384;
/// Maximum MIDI file size accepted by the parser and browser import preflight.
pub const MAX_MIDI_FILE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    Snare,
    Kick,
    ClosedHat,
    OpenHat,
    PedalHat,
    Ride,
    Crash,
    /// Legacy single "tom" identity from stored exercises and saved profiles.
    /// GM toms now classify into Tom1/Tom2/Tom3; this variant only remains so
    /// existing saved data still deserialises.
    Tom,
    Tom1,
    Tom2,
    Tom3,
    OtherPercussion,
    Unknown,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Articulation {
    #[default]
    Unspecified,
    Center,
    Rim,
    Closed,
    Open,
    Pedal,
    SnareWiresOn,
    SnareWiresOff,
}

impl Instrument {
    pub fn from_gm(note: u8) -> Self {
        Self::classify_gm(note).0
    }

    /// The identity used when matching an expected note against an observed
    /// strike. General MIDI names note 44 "pedal hi-hat" but it is a
    /// closed-hat strike with pedal articulation, while the keyboard/demo kit
    /// names the same cymbal `PedalHat`. Both descriptions must match one
    /// expected note; unrelated drums keep their own identity.
    pub fn matching_identity(self) -> Self {
        match self {
            Self::PedalHat => Self::ClosedHat,
            other => other,
        }
    }

    pub fn classify_gm(note: u8) -> (Self, Articulation) {
        match note {
            35 | 36 => (Self::Kick, Articulation::Center),
            37 => (Self::Snare, Articulation::Rim),
            38 | 40 => (Self::Snare, Articulation::Center),
            42 => (Self::ClosedHat, Articulation::Closed),
            // GM calls 44 "pedal hi-hat". It is a closed-hat strike for
            // matching purposes while retaining its pedal articulation.
            44 => (Self::ClosedHat, Articulation::Pedal),
            46 => (Self::OpenHat, Articulation::Open),
            51 | 53 | 59 => (Self::Ride, Articulation::Unspecified),
            // Tom 1 (high): 50 High Tom, 48 Hi-Mid Tom. Tom 2 (mid): 47
            // Low-Mid Tom, 45 Low Tom. Tom 3 (low/floor): 43 High Floor Tom,
            // 41 Low Floor Tom. Each group must engrave at its own distinct,
            // descending pitch, never at the snare line.
            50 | 48 => (Self::Tom1, Articulation::Unspecified),
            47 | 45 => (Self::Tom2, Articulation::Unspecified),
            43 | 41 => (Self::Tom3, Articulation::Unspecified),
            49 | 52 | 55 | 57 => (Self::Crash, Articulation::Unspecified),
            39 | 54 | 56 | 58 | 60..=81 => (Self::OtherPercussion, Articulation::Unspecified),
            _ => (Self::Unknown, Articulation::Unspecified),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MidiBinding {
    pub note: u8,
    /// Live Web MIDI channels are one-based.
    pub channel: u8,
    pub instrument: Instrument,
    #[serde(default)]
    pub articulation: Articulation,
}

pub fn classify_midi(
    note: u8,
    channel: u8,
    bindings: &[MidiBinding],
) -> (Instrument, Articulation) {
    bindings
        .iter()
        .find(|binding| binding.note == note && binding.channel == channel)
        .map(|binding| (binding.instrument, binding.articulation))
        .unwrap_or_else(|| Instrument::classify_gm(note))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hand {
    L,
    R,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExpectedHit {
    pub id: String,
    pub tick: u64,
    pub beat: f64,
    pub notation_beat: f64,
    pub raw_duration_ticks: Option<u64>,
    pub notation_duration_beats: f64,
    pub instrument: Instrument,
    #[serde(default)]
    pub articulation: Articulation,
    pub velocity: u8,
    pub accent: bool,
    #[serde(default)]
    pub grace: bool,
    pub hand: Hand,
    pub channel: u8,
    pub note: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TempoChange {
    pub tick: u64,
    pub beat: f64,
    pub bpm: f64,
}

#[derive(Debug, Clone)]
struct RawMidiNote {
    tick: u64,
    channel: u8,
    note: u8,
    velocity: u8,
    duration_ticks: Option<u64>,
}

fn nearest_written_value(beats: f64) -> f64 {
    [
        4.0,
        3.0,
        2.0,
        1.5,
        1.0,
        0.75,
        2.0 / 3.0,
        0.5,
        0.375,
        1.0 / 3.0,
        0.25,
        1.0 / 6.0,
        0.125,
    ]
    .into_iter()
    .find(|value| *value <= beats + 0.001)
    .unwrap_or(0.25)
}

fn rhythmic_grid(positions: &[f64]) -> f64 {
    let intervals: Vec<f64> = positions
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|interval| *interval > 0.001)
        .collect();
    let candidates = [
        4.0,
        3.0,
        2.0,
        1.5,
        1.0,
        0.75,
        2.0 / 3.0,
        0.5,
        0.375,
        1.0 / 3.0,
        0.25,
        1.0 / 6.0,
        0.125,
    ];
    candidates
        .into_iter()
        .filter_map(|grid| {
            let errors: Vec<f64> = intervals
                .iter()
                .map(|interval| {
                    let multiple = (*interval / grid).round().max(1.0);
                    (interval - multiple * grid).abs()
                })
                .collect();
            (errors.iter().copied().fold(0.0, f64::max) <= 0.06)
                .then(|| (grid, errors.iter().sum::<f64>()))
        })
        .min_by(|(a, a_error), (b, b_error)| {
            a_error.total_cmp(b_error).then_with(|| b.total_cmp(a))
        })
        .map(|(grid, _)| grid)
        .unwrap_or(0.25)
}

fn measure_beats(numerator: u8, denominator: u8) -> f64 {
    numerator as f64 * 4.0 / denominator.max(1) as f64
}

/// Infers written percussion values from onset spacing and bar context, never short MIDI gate time.
fn infer_notation(hits: &mut [ExpectedHit], meter: (u8, u8)) {
    let bar_beats = measure_beats(meter.0, meter.1);
    for index in 0..hits.len() {
        if hits[index].grace {
            continue;
        }
        let offset = hits[index].beat.rem_euclid(bar_beats);
        let has_leading_grace = hits[..index]
            .iter()
            .rev()
            .any(|candidate| candidate.grace && hits[index].beat - candidate.beat <= 0.2);
        if offset <= 0.2 && has_leading_grace {
            hits[index].notation_beat = hits[index].beat - offset;
        }
    }
    let mut positions: Vec<f64> = hits
        .iter()
        .filter(|hit| !hit.grace)
        .map(|hit| hit.notation_beat)
        .collect();
    if positions.is_empty() {
        positions = hits.iter().map(|hit| hit.beat).collect();
    }
    positions.sort_by(f64::total_cmp);
    positions.dedup_by(|a, b| (*a - *b).abs() < 0.001);
    let grid = rhythmic_grid(&positions);
    for hit in hits.iter_mut().filter(|hit| !hit.grace) {
        let triplet_position = (hit.notation_beat * 3.0).round() / 3.0;
        hit.notation_beat = if (triplet_position - hit.notation_beat).abs() <= 0.02 {
            triplet_position
        } else {
            (hit.notation_beat / grid).round() * grid
        };
    }
    positions = hits
        .iter()
        .filter(|hit| !hit.grace)
        .map(|hit| hit.notation_beat)
        .collect();
    positions.sort_by(f64::total_cmp);
    positions.dedup_by(|a, b| (*a - *b).abs() < 0.001);

    let mut counts: BTreeMap<i32, usize> = BTreeMap::new();
    for pair in positions.windows(2) {
        let delta = pair[1] - pair[0];
        if delta > 0.001 && delta <= bar_beats {
            let value = nearest_written_value(delta);
            *counts.entry((value * 24.0).round() as i32).or_default() += 1;
        }
    }
    let pulse = counts
        .into_iter()
        .max_by(|(a, ac), (b, bc)| ac.cmp(bc).then_with(|| b.cmp(a)))
        .map(|(twenty_fourths, _)| twenty_fourths as f64 / 24.0)
        .unwrap_or(1.0);

    let mut interval_counts: BTreeMap<i32, usize> = BTreeMap::new();
    for pair in positions.windows(2) {
        let delta = pair[1] - pair[0];
        if delta > 0.001 && delta <= bar_beats {
            *interval_counts
                .entry((nearest_written_value(delta) * 24.0).round() as i32)
                .or_default() += 1;
        }
    }
    for hit in hits.iter_mut().filter(|hit| !hit.grace) {
        let bar_end = ((hit.notation_beat / bar_beats).floor() + 1.0) * bar_beats;
        let next = positions
            .iter()
            .copied()
            .find(|position| *position > hit.notation_beat + 0.001)
            .unwrap_or(bar_end)
            .min(bar_end);
        let gap = (next - hit.notation_beat).max(0.25);
        let written_gap = nearest_written_value(gap);
        let repeated_mixed_value = interval_counts
            .get(&((written_gap * 24.0).round() as i32))
            .copied()
            .unwrap_or_default()
            >= 2;
        let infer_gap_as_note = gap <= pulse * 1.5 || repeated_mixed_value;
        hit.notation_duration_beats =
            nearest_written_value(if infer_gap_as_note { gap } else { pulse }).min(gap);
    }

    // Grace strokes remain part of the audible/scored timeline, but are
    // engraved against the principal note they ornament. This keeps their
    // deliberately early MIDI timestamp without allowing it to distort the
    // rhythmic grid used for the main voice.
    for index in 0..hits.len() {
        if !hits[index].grace {
            continue;
        }
        let principal = hits[index + 1..]
            .iter()
            .find(|candidate| !candidate.grace && candidate.beat - hits[index].beat <= 0.25);
        if let Some(principal) = principal {
            hits[index].notation_beat = principal.notation_beat;
            hits[index].notation_duration_beats = 0.125;
        }
    }
}

fn mark_grace_notes(hits: &mut [ExpectedHit], ticks_per_beat: u16) {
    let maximum_gate = (u64::from(ticks_per_beat) / 12).max(1);
    for index in 0..hits.len() {
        let instrument = hits[index].instrument;
        let beat = hits[index].beat;
        let velocity = hits[index].velocity;
        let gate = hits[index].raw_duration_ticks;
        let has_principal = hits[index + 1..]
            .iter()
            .take_while(|candidate| candidate.beat - beat <= 0.2)
            .any(|candidate| {
                candidate.instrument == instrument
                    && candidate.beat > beat + 0.001
                    && candidate.velocity >= velocity.saturating_add(20)
            });
        hits[index].grace =
            velocity <= 64 && gate.is_some_and(|gate| gate <= maximum_gate) && has_principal;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Exercise {
    pub id: String,
    pub title: String,
    pub content_hash: String,
    pub schema_version: u16,
    pub ticks_per_beat: u16,
    pub tempo_bpm: f64,
    #[serde(default)]
    pub tempo_map: Vec<TempoChange>,
    pub meter_numerator: u8,
    pub meter_denominator: u8,
    pub hits: Vec<ExpectedHit>,
    pub track_names: Vec<String>,
    #[serde(default)]
    pub playable_tracks: Vec<PlayableTrack>,
    pub selected_track: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PlayableTrack {
    /// The original SMF track index. This deliberately differs from the
    /// position in `playable_tracks` when a conductor track is present.
    pub index: usize,
    pub name: String,
    pub instruments: Vec<Instrument>,
}

#[derive(Debug, Error)]
pub enum MidiError {
    #[error("The MIDI file is malformed or truncated: {0}")]
    Parse(String),
    #[error("MIDI files larger than {} MB are not supported", MAX_MIDI_FILE_BYTES / (1024 * 1024))]
    FileTooLarge,
    #[error("SMPTE timing is not supported; use a PPQ MIDI file")]
    Smpte,
    #[error("MIDI PPQ resolution must be greater than zero")]
    InvalidPpq,
    #[error("MIDI tempo must be greater than zero")]
    InvalidTempo,
    #[error("MIDI time signature must have a non-zero numerator and a supported denominator")]
    InvalidMeter,
    #[error("This file contains too many events (limit 100,000)")]
    TooManyEvents,
    #[error("No playable note-on events were found")]
    NoNotes,
}

pub fn parse_midi(
    bytes: &[u8],
    filename: &str,
    selected_track: Option<usize>,
) -> Result<Exercise, MidiError> {
    if bytes.len() > MAX_MIDI_FILE_BYTES {
        return Err(MidiError::FileTooLarge);
    }
    let smf = Smf::parse(bytes).map_err(|e| MidiError::Parse(e.to_string()))?;
    let ppq = match smf.header.timing {
        Timing::Metrical(v) if v.as_int() > 0 => v.as_int(),
        Timing::Metrical(_) => return Err(MidiError::InvalidPpq),
        _ => return Err(MidiError::Smpte),
    };
    let event_count: usize = smf.tracks.iter().map(Vec::len).sum();
    if event_count > 100_000 {
        return Err(MidiError::TooManyEvents);
    }

    let mut tempo_events = BTreeMap::new();
    let mut meter_events = BTreeMap::new();
    let mut names = vec![];
    let mut candidates: Vec<Vec<RawMidiNote>> = vec![];
    let mut lyrics_by_track: Vec<BTreeMap<u64, Vec<String>>> = vec![];
    let mut invalid_tempo = false;
    let mut invalid_meter = false;
    for (ti, track) in smf.tracks.iter().enumerate() {
        let mut tick = 0u64;
        let mut notes: Vec<RawMidiNote> = vec![];
        let mut pending: HashMap<(u8, u8), Vec<usize>> = HashMap::new();
        let mut lyrics: BTreeMap<u64, Vec<String>> = BTreeMap::new();
        let mut name = format!("Track {}", ti + 1);
        for ev in track {
            tick += ev.delta.as_int() as u64;
            match ev.kind {
                TrackEventKind::Meta(MetaMessage::TrackName(raw)) => {
                    name = String::from_utf8_lossy(raw).to_string()
                }
                TrackEventKind::Meta(MetaMessage::Tempo(v)) => {
                    if v.as_int() == 0 {
                        invalid_tempo = true;
                    } else {
                        tempo_events.entry(tick).or_insert(v.as_int());
                    }
                }
                TrackEventKind::Meta(MetaMessage::TimeSignature(n, d, _, _)) => {
                    if n == 0 || d > 7 {
                        invalid_meter = true;
                    } else {
                        meter_events.entry(tick).or_insert((n, 2u8.pow(d as u32)));
                    }
                }
                TrackEventKind::Meta(MetaMessage::Lyric(raw))
                | TrackEventKind::Meta(MetaMessage::Text(raw))
                | TrackEventKind::Meta(MetaMessage::Marker(raw))
                | TrackEventKind::Meta(MetaMessage::CuePoint(raw)) => {
                    let text = String::from_utf8_lossy(raw).trim().to_uppercase();
                    if text == "R" || text == "L" || text == "F" {
                        lyrics.entry(tick).or_default().push(text);
                    }
                }
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOn { key, vel },
                } if vel.as_int() > 0 => {
                    let index = notes.len();
                    notes.push(RawMidiNote {
                        tick,
                        channel: channel.as_int(),
                        note: key.as_int(),
                        velocity: vel.as_int(),
                        duration_ticks: None,
                    });
                    pending
                        .entry((channel.as_int(), key.as_int()))
                        .or_default()
                        .push(index);
                }
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOff { key, .. },
                }
                | TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOn { key, vel: _ },
                } => {
                    if let Some(indices) = pending.get_mut(&(channel.as_int(), key.as_int()))
                        && !indices.is_empty()
                    {
                        let index = indices.remove(0);
                        notes[index].duration_ticks = Some(tick.saturating_sub(notes[index].tick));
                    }
                }
                _ => {}
            }
        }
        names.push(name);
        candidates.push(notes);
        lyrics_by_track.push(lyrics);
    }
    if invalid_tempo {
        return Err(MidiError::InvalidTempo);
    }
    if invalid_meter {
        return Err(MidiError::InvalidMeter);
    }
    let meter = meter_events.values().next().copied().unwrap_or((4, 4));
    // Format-0 files place every channel in one physical track. When that
    // track contains channel 10 percussion, melodic channels are accompaniment
    // rather than additional drum instruments and must not enter notation or
    // scoring.
    if smf.header.format == Format::SingleTrack
        && let Some(notes) = candidates.first_mut()
        && notes.iter().any(|note| note.channel == 9)
    {
        notes.retain(|note| note.channel == 9);
    }
    tempo_events.entry(0).or_insert(500_000);
    let tempo_map: Vec<TempoChange> = tempo_events
        .into_iter()
        .map(|(tick, micros_per_quarter)| TempoChange {
            tick,
            beat: tick as f64 / ppq as f64,
            bpm: 60_000_000.0 / micros_per_quarter as f64,
        })
        .collect();
    let tempo = tempo_map[0].bpm;
    let has_channel_ten = candidates.iter().flatten().any(|note| note.channel == 9);
    let playable_tracks = candidates
        .iter()
        .enumerate()
        .filter(|(_, notes)| {
            !notes.is_empty() && (!has_channel_ten || notes.iter().any(|note| note.channel == 9))
        })
        .map(|(index, notes)| {
            let mut instruments = notes
                .iter()
                .map(|note| Instrument::from_gm(note.note))
                .filter(|instrument| *instrument != Instrument::Unknown)
                .collect::<Vec<_>>();
            instruments.sort_by_key(|instrument| *instrument as u8);
            instruments.dedup();
            PlayableTrack {
                index,
                name: names[index].clone(),
                instruments,
            }
        })
        .collect::<Vec<_>>();
    let track_index = selected_track
        .filter(|i| *i < candidates.len())
        .unwrap_or_else(|| {
            candidates
                .iter()
                .enumerate()
                .max_by_key(|(i, ns)| {
                    let channel_ten = ns.iter().filter(|note| note.channel == 9).count();
                    let recognised = ns
                        .iter()
                        .filter(|note| Instrument::from_gm(note.note) != Instrument::Unknown)
                        .count();
                    (channel_ten, recognised, ns.len(), usize::MAX - *i)
                })
                .map(|(i, _)| i)
                .unwrap_or(0)
        });
    let raw_notes = candidates.get(track_index).cloned().unwrap_or_default();
    if raw_notes.is_empty() {
        return Err(MidiError::NoNotes);
    }
    let mut warnings = vec![];
    if meter_events.values().any(|signature| *signature != meter) {
        warnings.push(
            "MIDI time signature changes are not supported; using the first signature throughout."
                .into(),
        );
    }
    if playable_tracks.len() > 1 && selected_track.is_none() {
        warnings.push(format!(
            "Multiple note tracks found; selected ‘{}’. Choose another track if needed.",
            names[track_index]
        ));
    }
    // Exporters commonly split sticking text between the drum track and a
    // conductor/annotation track. Local annotations win at the same tick, but
    // annotations on other tracks fill any local gaps.
    let local_lyrics = &lyrics_by_track[track_index];
    let mut merged_lyrics = local_lyrics.clone();
    for (index, track) in lyrics_by_track.iter().enumerate() {
        if index == track_index {
            continue;
        }
        for (tick, values) in track {
            if !local_lyrics.contains_key(tick) {
                merged_lyrics
                    .entry(*tick)
                    .or_default()
                    .extend(values.iter().cloned());
            }
        }
    }
    let lyrics = &merged_lyrics;
    let mut tick_counts: HashMap<u64, usize> = HashMap::new();
    for note in &raw_notes {
        *tick_counts.entry(note.tick).or_default() += 1;
    }
    // Positional rank of each note within its onset tick, used to pair
    // per-note sticking labels on simultaneous strokes (issue 113).
    let mut tick_ranks: HashMap<u64, usize> = HashMap::new();
    let mut hits = vec![];
    let mut missing = 0usize;
    let mut ambiguous = 0usize;
    for (i, raw) in raw_notes.into_iter().enumerate() {
        let RawMidiNote {
            tick,
            channel,
            note,
            velocity,
            duration_ticks,
        } = raw;
        let count = tick_counts.get(&tick).copied().unwrap_or(1);
        let rank = {
            let slot = tick_ranks.entry(tick).or_default();
            let value = *slot;
            *slot += 1;
            value
        };
        let hand = match (lyrics.get(&tick), count) {
            // Fully labelled onset: one lyric per simultaneous note, in file
            // order. "R"/"L" stick hands; "F" marks an explicit foot stroke,
            // which must never receive a hand label.
            (Some(v), n) if n > 0 && v.len() == n => match v[rank].as_str() {
                "R" => Hand::R,
                "L" => Hand::L,
                "F" => Hand::Unknown,
                _ => {
                    ambiguous += 1;
                    Hand::Unknown
                }
            },
            (Some(_), _) => {
                ambiguous += 1;
                Hand::Unknown
            }
            _ => {
                missing += 1;
                Hand::Unknown
            }
        };
        let (instrument, articulation) = Instrument::classify_gm(note);
        if instrument == Instrument::Unknown {
            warnings.push(format!(
                "MIDI note {note} is not in the supported GM percussion map."
            ));
        }
        hits.push(ExpectedHit {
            id: format!("n{i}"),
            tick,
            beat: tick as f64 / ppq as f64,
            notation_beat: tick as f64 / ppq as f64,
            raw_duration_ticks: duration_ticks,
            notation_duration_beats: 0.25,
            instrument,
            articulation,
            velocity,
            accent: velocity >= 105,
            grace: false,
            hand,
            channel,
            note,
        });
    }
    warnings.sort();
    warnings.dedup();
    mark_grace_notes(&mut hits, ppq);
    infer_notation(&mut hits, meter);
    let shifted = hits
        .iter()
        .filter(|hit| !hit.grace)
        .filter(|hit| (hit.notation_beat - hit.beat).abs() > 0.04)
        .filter(|hit| {
            !hits.iter().any(|candidate| {
                candidate.grace
                    && (candidate.notation_beat - hit.notation_beat).abs() < 0.001
                    && hit.beat - candidate.beat <= 0.2
            })
        })
        .count();
    if shifted > 0 {
        warnings.push(format!("{shifted} onset(s) were quantised by more than 0.04 beats for notation; playback timing is preserved."));
    }
    if ambiguous > 0 {
        warnings.push(format!(
            "{ambiguous} note(s) had ambiguous same-tick lyric sticking and show as ·."
        ));
    }
    if missing > 0 {
        warnings.push(format!(
            "{missing} note(s) have no aligned R/L lyric and show as ·."
        ));
    }
    let hash: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let title = filename
        .strip_suffix(".midi")
        .or_else(|| filename.strip_suffix(".mid"))
        .or_else(|| filename.strip_suffix(".MIDI"))
        .or_else(|| filename.strip_suffix(".MID"))
        .unwrap_or(filename)
        .to_string();
    Ok(Exercise {
        id: format!("import-{}", &hash[..12]),
        title,
        content_hash: hash,
        schema_version: 1,
        ticks_per_beat: ppq,
        tempo_bpm: tempo,
        tempo_map,
        meter_numerator: meter.0,
        meter_denominator: meter.1,
        hits,
        track_names: names,
        playable_tracks,
        selected_track: track_index,
        warnings,
    })
}

pub fn paradiddle() -> Exercise {
    let hands = [
        Hand::R,
        Hand::L,
        Hand::R,
        Hand::R,
        Hand::L,
        Hand::R,
        Hand::L,
        Hand::L,
    ];
    let mut hits = vec![];
    for bar in 0..4 {
        for (step, hand) in hands.iter().enumerate() {
            let beat = bar as f64 * 4.0 + step as f64 * 0.5;
            hits.push(ExpectedHit {
                id: format!("p-{bar}-{step}"),
                tick: (beat * 480.0) as u64,
                beat,
                notation_beat: beat,
                raw_duration_ticks: None,
                notation_duration_beats: 0.5,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: if step == 0 || step == 4 { 120 } else { 88 },
                accent: step == 0 || step == 4,
                grace: false,
                hand: *hand,
                channel: 9,
                note: 38,
            });
        }
    }
    Exercise {
        id: "single-paradiddle".into(),
        title: "Single Paradiddle".into(),
        // The canonical startup identity (issue 122): the startup paradiddle and
        // the selectable built-in library entry `single-paradiddle` must share one
        // logical identity so history, high scores and favourites key to the same
        // exercise. The value equals the manifest's `sha256` for
        // `midi/single-paradiddle.mid` (whose parsed hits match this model exactly);
        // web tests pin that agreement.
        content_hash: "bfe7cb6da2132783fbad28a45a43aaaa392dd914c7e3d6ee11756db811bb5f49".into(),
        schema_version: 1,
        ticks_per_beat: 480,
        tempo_bpm: 60.0,
        tempo_map: vec![TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 60.0,
        }],
        meter_numerator: 4,
        meter_denominator: 4,
        hits,
        track_names: vec!["Paradiddle".into()],
        playable_tracks: vec![PlayableTrack {
            index: 0,
            name: "Paradiddle".into(),
            instruments: vec![Instrument::Snare],
        }],
        selected_track: 0,
        warnings: vec![],
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObservedHit {
    pub timestamp_ms: f64,
    pub instrument: Instrument,
    #[serde(default)]
    pub articulation: Articulation,
    pub velocity: u8,
    pub source: InputSource,
    pub raw_note: Option<u8>,
    pub raw_channel: Option<u8>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InputSource {
    Demo,
    Midi,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Judgement {
    Perfect,
    Good,
    /// Read-only compatibility for sessions saved by scoring v1.
    OnTime,
    Early,
    Late,
    Missed,
    Extra,
    WrongInstrument,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ScoringConfig {
    pub perfect_ms: f64,
    pub good_ms: f64,
    pub match_ms: f64,
    /// Retained for source compatibility with scoring v2. Scoring v3 uses
    /// fixed, judgement-level points rather than an interpolated curve.
    pub good_floor_score: f64,
    /// Retained for source compatibility with scoring v2. Scoring v3 uses
    /// fixed, judgement-level points rather than an interpolated curve.
    pub match_edge_score: f64,
}
pub const DEFAULT_PERFECT_MS: f64 = 20.0;
pub const DEFAULT_GOOD_MS: f64 = 60.0;
pub const DEFAULT_MATCH_MS: f64 = 100.0;

impl Default for ScoringConfig {
    fn default() -> Self {
        Self {
            perfect_ms: DEFAULT_PERFECT_MS,
            good_ms: DEFAULT_GOOD_MS,
            match_ms: DEFAULT_MATCH_MS,
            good_floor_score: 95.0,
            match_edge_score: 60.0,
        }
    }
}

impl ScoringConfig {
    fn boundaries(self) -> (f64, f64, f64) {
        let perfect = self.perfect_ms.max(0.0);
        let good = self.good_ms.max(perfect);
        let matched = self.match_ms.max(good);
        (perfect, good, matched)
    }

    pub fn classify(self, timing_error_ms: f64) -> Judgement {
        let (perfect, good, matched) = self.boundaries();
        let magnitude = timing_error_ms.abs();
        if magnitude <= perfect {
            Judgement::Perfect
        } else if magnitude <= good {
            Judgement::Good
        } else if magnitude <= matched && timing_error_ms < 0.0 {
            Judgement::Early
        } else if magnitude <= matched {
            Judgement::Late
        } else {
            Judgement::Missed
        }
    }

    pub fn note_score(self, timing_error_ms: f64) -> f64 {
        match self.classify(timing_error_ms) {
            Judgement::Perfect => 100.0,
            Judgement::Good => 95.0,
            Judgement::Early | Judgement::Late => 60.0,
            Judgement::OnTime => 95.0,
            Judgement::Missed | Judgement::Extra | Judgement::WrongInstrument => 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HitResult {
    pub expected_id: Option<String>,
    pub expected_beat: Option<f64>,
    #[serde(default)]
    pub expected_timestamp_ms: Option<f64>,
    pub observed_ms: Option<f64>,
    #[serde(default)]
    pub actual_timestamp_ms: Option<f64>,
    pub error_ms: Option<f64>,
    pub window_ms: f64,
    pub instrument: Instrument,
    #[serde(default)]
    pub midi_note: Option<u8>,
    pub judgement: Judgement,
    /// Read-only compatibility for the v1 "Excellent" flag.
    #[serde(default)]
    pub excellent: bool,
    #[serde(default)]
    pub note_score: f64,
    #[serde(default)]
    pub missed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionSummary {
    pub score: Option<f64>,
    pub matched: usize,
    pub expected: usize,
    pub missed: usize,
    pub extras: usize,
    pub wrong_instrument: usize,
    pub mean_abs_error_ms: Option<f64>,
    pub signed_mean_error_ms: Option<f64>,
    #[serde(default)]
    pub timing_consistency_ms: Option<f64>,
    pub scoring_version: String,
    pub results: Vec<HitResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ScoringFeedback {
    pub result: HitResult,
    pub confirmed: bool,
}

#[derive(Debug, Clone, Error, PartialEq)]
pub enum IncrementalScoringError {
    #[error("scoring event time must be finite")]
    NonFiniteTime,
    #[error(
        "MIDI event at {event_ms:.3} ms arrived behind the confirmed scoring frontier at {watermark_ms:.3} ms"
    )]
    LateDelivery { event_ms: f64, watermark_ms: f64 },
    #[error(
        "local scoring workload exceeded its safe limit ({expected} expected × {observed} observed events)"
    )]
    Overloaded { expected: usize, observed: usize },
}

#[derive(Debug, Clone)]
struct IncrementalExpected {
    hit: ExpectedHit,
    target_ms: f64,
    confirmed: bool,
}

#[derive(Debug, Clone)]
struct IncrementalObserved {
    hit: ObservedHit,
    calibrated_ms: f64,
    arrival: usize,
    consumed: bool,
    confirmed_invalid: bool,
}

/// Per-instrument view of the unconfirmed expected notes, ordered by target.
///
/// Expected notes are confirmed in target order within one instrument (the
/// global frontier always settles the earliest remaining target), so `cursor`
/// is the first entry whose note is still unconfirmed. `indices` keeps every
/// note, including confirmed ones, because the wrong-instrument classification
/// deliberately considers the whole window, exactly as the previous full scan
/// did.
#[derive(Debug, Clone)]
struct ExpectedInstrumentIndex {
    instrument: Instrument,
    indices: Vec<usize>,
    cursor: usize,
}

#[cfg(test)]
thread_local! {
    /// Deterministic work counter for the expected-note scan in
    /// `local_candidates`, so a regression back to a full scan fails a test
    /// without relying on wall-clock timing.
    static EXPECTED_SCAN_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Debug, Clone, Default)]
struct LocalPlan {
    utility_points: i32,
    matches: usize,
    exact_notes: usize,
    total_error_ns: i64,
    pairs: Vec<(usize, usize)>,
}

fn prefer_local_plan(candidate: &LocalPlan, current: &LocalPlan) -> bool {
    candidate.utility_points > current.utility_points
        || (candidate.utility_points == current.utility_points
            && (candidate.matches > current.matches
                || (candidate.matches == current.matches
                    && (candidate.exact_notes > current.exact_notes
                        || (candidate.exact_notes == current.exact_notes
                            && (candidate.total_error_ns < current.total_error_ns
                                || (candidate.total_error_ns == current.total_error_ns
                                    && candidate.pairs < current.pairs)))))))
}

/// Authoritative, event-time scoring engine for scoring policy v4.
///
/// Expected notes are finalized in musical-time order once their inclusive
/// matching window has closed. At each frontier the engine optimizes the
/// actual score numerator over only the hits delivered by that frontier and
/// the expected notes those hits can reach. This prevents overlapping windows
/// from creating an unbounded reassignment chain.
#[derive(Debug, Clone)]
pub struct IncrementalScorer {
    expected: Vec<IncrementalExpected>,
    expected_order: Vec<usize>,
    expected_by_instrument: Vec<ExpectedInstrumentIndex>,
    observed: Vec<IncrementalObserved>,
    expected_results: Vec<Option<HitResult>>,
    invalid_results: Vec<HitResult>,
    confirmed_log: Vec<HitResult>,
    feedback_cursor: usize,
    bpm: f64,
    origin_ms: f64,
    config: ScoringConfig,
    tempo_map: Vec<TempoChange>,
    watermark_ms: f64,
    next_expected: usize,
    next_arrival: usize,
    unsettled: usize,
    dead_observed: usize,
    revision: u64,
    overloaded: bool,
}

impl IncrementalScorer {
    pub fn new(
        expected: &[ExpectedHit],
        bpm: f64,
        origin_ms: f64,
        config: ScoringConfig,
        tempo_map: &[TempoChange],
    ) -> Self {
        let expected = expected
            .iter()
            .cloned()
            .map(|mut hit| {
                hit.instrument = hit.instrument.matching_identity();
                IncrementalExpected {
                    target_ms: origin_ms + elapsed_ms_at_beat(hit.beat, bpm, tempo_map),
                    hit,
                    confirmed: false,
                }
            })
            .collect::<Vec<_>>();
        let mut expected_order = (0..expected.len()).collect::<Vec<_>>();
        expected_order.sort_by(|left, right| {
            expected[*left]
                .target_ms
                .total_cmp(&expected[*right].target_ms)
                .then(left.cmp(right))
        });
        let expected_results = vec![None; expected.len()];
        let mut scorer = Self {
            expected,
            expected_order,
            expected_by_instrument: Vec::new(),
            observed: Vec::new(),
            expected_results,
            invalid_results: Vec::new(),
            confirmed_log: Vec::new(),
            feedback_cursor: 0,
            bpm,
            origin_ms,
            config,
            tempo_map: tempo_map.to_vec(),
            watermark_ms: f64::NEG_INFINITY,
            next_expected: 0,
            next_arrival: 0,
            unsettled: 0,
            dead_observed: 0,
            revision: 0,
            overloaded: false,
        };
        scorer.rebuild_expected_index();
        scorer.unsettled = scorer.expected.len();
        scorer
    }

    /// Rebuild the per-instrument expected index after a target change.
    ///
    /// Only retiming moves targets, and it re-sorts the global order too, so a
    /// full rebuild keeps both views consistent.
    fn rebuild_expected_index(&mut self) {
        self.expected_by_instrument.clear();
        for index in 0..self.expected.len() {
            let instrument = self.expected[index].hit.instrument;
            let slot = match self
                .expected_by_instrument
                .iter()
                .position(|slot| slot.instrument == instrument)
            {
                Some(slot) => slot,
                None => {
                    self.expected_by_instrument.push(ExpectedInstrumentIndex {
                        instrument,
                        indices: Vec::new(),
                        cursor: 0,
                    });
                    self.expected_by_instrument.len() - 1
                }
            };
            self.expected_by_instrument[slot].indices.push(index);
        }
        for slot in 0..self.expected_by_instrument.len() {
            let indices = &mut self.expected_by_instrument[slot].indices;
            indices.sort_by(|left, right| {
                self.expected[*left]
                    .target_ms
                    .total_cmp(&self.expected[*right].target_ms)
                    .then(left.cmp(right))
            });
            let cursor = self.expected_by_instrument[slot]
                .indices
                .iter()
                .position(|index| !self.expected[*index].confirmed)
                .unwrap_or(self.expected_by_instrument[slot].indices.len());
            self.expected_by_instrument[slot].cursor = cursor;
        }
    }

    fn advance_expected_cursor(&mut self, instrument: Instrument) {
        let Some(slot) = self
            .expected_by_instrument
            .iter_mut()
            .find(|slot| slot.instrument == instrument)
        else {
            return;
        };
        while let Some(index) = slot.indices.get(slot.cursor) {
            if !self.expected[*index].confirmed {
                break;
            }
            slot.cursor += 1;
        }
    }

    /// Whether some expected note of a *different* instrument lies within the
    /// matching window of a hit at `calibrated_ms`.
    fn window_holds_other_instrument(
        &self,
        calibrated_ms: f64,
        instrument: Instrument,
        only_unconfirmed: bool,
    ) -> bool {
        let match_ms = self.config.boundaries().2;
        self.expected_by_instrument
            .iter()
            .filter(|slot| slot.instrument != instrument)
            .any(|slot| {
                let start = if only_unconfirmed { slot.cursor } else { 0 };
                let indices = &slot.indices[start..];
                let first = indices.partition_point(|index| {
                    self.expected[*index].target_ms < calibrated_ms - match_ms
                });
                indices[first..]
                    .iter()
                    .take_while(|index| {
                        self.expected[**index].target_ms <= calibrated_ms + match_ms
                    })
                    .any(|index| !only_unconfirmed || !self.expected[*index].confirmed)
            })
    }

    /// Drop settled observed hits once they outnumber the live ones.
    ///
    /// Consumed hits and confirmed-invalid hits can never be read again: their
    /// results live in the confirmed log. Compacting amortises to O(1) per hit
    /// (the retain only runs when at least half the vector is dead) and keeps
    /// every per-tick scan proportional to the live window instead of the
    /// whole session.
    fn compact_observed(&mut self) {
        if self.dead_observed == 0 || self.dead_observed * 2 < self.observed.len() {
            return;
        }
        self.observed
            .retain(|item| !item.consumed && !item.confirmed_invalid);
        self.dead_observed = 0;
    }

    pub fn origin_ms(&self) -> f64 {
        self.origin_ms
    }

    pub fn watermark_ms(&self) -> f64 {
        self.watermark_ms
    }

    pub fn is_overloaded(&self) -> bool {
        self.overloaded
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of expected notes whose decision frontier has not yet passed
    /// the settled watermark, so their results can still change.
    ///
    /// A seamless playback handoff (issue 158) must not finalize an attempt
    /// whose remaining notes have not been settled yet: it retains this
    /// ledger and only acts on its summary once this count reaches zero.
    pub fn unsettled_expected(&self) -> usize {
        self.unsettled
    }

    /// Whether an incoming hit at `calibrated_ms` can still be attributed to
    /// this attempt by event time: some unconfirmed expected note of the same
    /// instrument has a matching window covering the hit, and the time is not
    /// behind the settled watermark. Boundary hits are routed by this
    /// expected identity, so each hit is counted exactly once by the ledger
    /// that can actually match it.
    pub fn can_attribute(&self, calibrated_ms: f64, instrument: Instrument) -> bool {
        let instrument = instrument.matching_identity();
        calibrated_ms.is_finite()
            && calibrated_ms + 0.000_001 >= self.watermark_ms
            && self.expected_reaches(calibrated_ms, instrument)
    }

    /// Whether an unconfirmed expected note of `instrument` has a matching
    /// window covering `calibrated_ms`.
    fn expected_reaches(&self, calibrated_ms: f64, instrument: Instrument) -> bool {
        let match_ms = self.config.boundaries().2;
        let Some(slot) = self
            .expected_by_instrument
            .iter()
            .find(|slot| slot.instrument == instrument)
        else {
            return false;
        };
        let indices = &slot.indices[slot.cursor..];
        let first = indices.partition_point(|index| {
            self.expected[*index].target_ms < calibrated_ms - match_ms - 0.000_001
        });
        indices[first..]
            .iter()
            .take_while(|index| {
                self.expected[**index].target_ms <= calibrated_ms + match_ms + 0.000_001
            })
            .next()
            .is_some()
    }

    pub fn observe(
        &mut self,
        hit: ObservedHit,
        calibrated_ms: f64,
    ) -> Result<(), IncrementalScoringError> {
        let arrival = self.next_arrival;
        self.next_arrival += 1;
        self.observe_with_arrival(hit, calibrated_ms, arrival)
    }

    fn observe_with_arrival(
        &mut self,
        mut hit: ObservedHit,
        calibrated_ms: f64,
        arrival: usize,
    ) -> Result<(), IncrementalScoringError> {
        if !calibrated_ms.is_finite() {
            return Err(IncrementalScoringError::NonFiniteTime);
        }
        hit.instrument = hit.instrument.matching_identity();
        if calibrated_ms + 0.000_001 < self.watermark_ms {
            return Err(IncrementalScoringError::LateDelivery {
                event_ms: calibrated_ms,
                watermark_ms: self.watermark_ms,
            });
        }
        self.observed.push(IncrementalObserved {
            hit,
            calibrated_ms,
            arrival,
            consumed: false,
            confirmed_invalid: false,
        });
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn advance_event_time(&mut self, watermark_ms: f64) -> Result<(), IncrementalScoringError> {
        if !watermark_ms.is_finite() {
            return Err(IncrementalScoringError::NonFiniteTime);
        }
        if watermark_ms <= self.watermark_ms {
            return Ok(());
        }
        self.watermark_ms = watermark_ms;
        let match_ms = self.config.boundaries().2;
        while let Some(&expected_index) = self.expected_order.get(self.next_expected) {
            let decision_frontier = self.expected[expected_index].target_ms + 2.0 * match_ms;
            if decision_frontier + 0.000_001 >= watermark_ms {
                break;
            }
            // Settle at this note's own event-time frontier even when a frame
            // advances across several notes. A delayed frame or final drain
            // must not give an old note access to future-timestamped hits.
            self.finalize_expected(expected_index, decision_frontier + 0.000_001)?;
            self.next_expected += 1;
        }
        self.finalize_invalid_hits(watermark_ms);
        self.compact_observed();
        Ok(())
    }

    pub fn retime(&mut self, bpm: f64, tempo_map: &[TempoChange]) {
        self.bpm = bpm;
        self.tempo_map = tempo_map.to_vec();
        for expected in &mut self.expected {
            if !expected.confirmed {
                expected.target_ms = self.origin_ms
                    + elapsed_ms_at_beat(expected.hit.beat, self.bpm, &self.tempo_map);
            }
        }
        self.expected_order.sort_by(|left, right| {
            self.expected[*left]
                .target_ms
                .total_cmp(&self.expected[*right].target_ms)
                .then(left.cmp(right))
        });
        // A retime only moves unconfirmed targets, so a retimed note can sort
        // before an already-confirmed one. The cursor must point at the first
        // unconfirmed note in the new order: a binary partition would assume
        // the confirmed notes form a prefix and could skip an unconfirmed note
        // that now sits between two confirmed ones.
        self.next_expected = self
            .expected_order
            .iter()
            .position(|index| !self.expected[*index].confirmed)
            .unwrap_or(self.expected_order.len());
        self.rebuild_expected_index();
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn rebase_origin(&mut self, next_origin_ms: f64) {
        let shift = next_origin_ms - self.origin_ms;
        if !shift.is_finite() || shift == 0.0 {
            return;
        }
        self.origin_ms = next_origin_ms;
        if self.watermark_ms.is_finite() {
            self.watermark_ms += shift;
        }
        for expected in &mut self.expected {
            expected.target_ms += shift;
        }
        for observed in &mut self.observed {
            observed.calibrated_ms += shift;
            observed.hit.timestamp_ms += shift;
        }
        for result in self.expected_results.iter_mut().flatten() {
            result.expected_timestamp_ms = result.expected_timestamp_ms.map(|value| value + shift);
            result.observed_ms = result.observed_ms.map(|value| value + shift);
            result.actual_timestamp_ms = result.actual_timestamp_ms.map(|value| value + shift);
        }
        for result in &mut self.invalid_results {
            result.observed_ms = result.observed_ms.map(|value| value + shift);
            result.actual_timestamp_ms = result.actual_timestamp_ms.map(|value| value + shift);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn local_plan(
        &mut self,
        expected_indices: &[usize],
        observed_indices: &[usize],
    ) -> Result<LocalPlan, IncrementalScoringError> {
        let work = expected_indices
            .len()
            .saturating_mul(observed_indices.len());
        if work > SCORING_LOCAL_WORK_LIMIT {
            self.overloaded = true;
            return Err(IncrementalScoringError::Overloaded {
                expected: expected_indices.len(),
                observed: observed_indices.len(),
            });
        }
        let rows = expected_indices.len();
        let columns = observed_indices.len();
        let mut plans = vec![vec![LocalPlan::default(); columns + 1]; rows + 1];
        let match_ms = self.config.boundaries().2;
        for row in (0..rows).rev() {
            for column in (0..columns).rev() {
                let mut best = plans[row + 1][column].clone();
                let skip_observed = plans[row][column + 1].clone();
                if prefer_local_plan(&skip_observed, &best) {
                    best = skip_observed;
                }
                let expected_index = expected_indices[row];
                let observed_index = observed_indices[column];
                let expected = &self.expected[expected_index];
                let observed = &self.observed[observed_index];
                let error = observed.calibrated_ms - expected.target_ms;
                if expected.hit.instrument == observed.hit.instrument
                    && error.is_finite()
                    && error.abs() <= match_ms
                {
                    let mut matched = plans[row + 1][column + 1].clone();
                    matched.utility_points += self.config.note_score(error).round() as i32
                        + SCORING_INVALID_HIT_PENALTY.round() as i32;
                    matched.matches += 1;
                    matched.exact_notes +=
                        usize::from(observed.hit.raw_note == Some(expected.hit.note));
                    matched.total_error_ns += (error.abs() * 1_000_000.0).round() as i64;
                    matched.pairs.insert(0, (expected_index, observed_index));
                    if prefer_local_plan(&matched, &best) {
                        best = matched;
                    }
                }
                plans[row][column] = best;
            }
        }
        Ok(plans[0][0].clone())
    }

    fn local_candidates(
        &self,
        instrument: Instrument,
        watermark_ms: f64,
        include_future_observed: bool,
        maximum_expected_ms: Option<f64>,
    ) -> (Vec<usize>, Vec<usize>) {
        let match_ms = self.config.boundaries().2;
        let mut observed = self
            .observed
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                !item.consumed
                    && !item.confirmed_invalid
                    && item.hit.instrument == instrument
                    && (include_future_observed || item.calibrated_ms <= watermark_ms + 0.000_001)
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        observed.sort_by(|left, right| {
            self.observed[*left]
                .calibrated_ms
                .total_cmp(&self.observed[*right].calibrated_ms)
                .then(
                    self.observed[*left]
                        .arrival
                        .cmp(&self.observed[*right].arrival),
                )
        });
        // The observed candidates are sorted by calibrated time, so an
        // expected note is within the matching window of one of them exactly
        // when the sorted times contain a value in [target - match, target +
        // match]. That replaces the former expected x observed nested scan.
        let mut expected = Vec::new();
        // Expected targets are sorted, so the scan stops at the last target
        // that could still lie inside some observed candidate's window. This
        // is exactly the filter the former full scan applied, but it makes
        // provisional feedback (no explicit maximum) proportional to the live
        // window instead of every future expected note.
        let upper_ms = maximum_expected_ms.unwrap_or_else(|| {
            observed
                .last()
                .map(|index| self.observed[*index].calibrated_ms + match_ms)
                .unwrap_or(f64::NEG_INFINITY)
        });
        if let Some(slot) = self
            .expected_by_instrument
            .iter()
            .find(|slot| slot.instrument == instrument)
        {
            for &index in &slot.indices[slot.cursor..] {
                #[cfg(test)]
                EXPECTED_SCAN_STEPS.with(|steps| steps.set(steps.get() + 1));
                // A retime can interleave confirmed notes after the cursor
                // (the cursor is the first unconfirmed, not a partition).
                if self.expected[index].confirmed {
                    continue;
                }
                let target_ms = self.expected[index].target_ms;
                if target_ms > upper_ms + 0.000_001 {
                    break;
                }
                let first = observed.partition_point(|observed_index| {
                    self.observed[*observed_index].calibrated_ms < target_ms - match_ms
                });
                if observed[first..]
                    .iter()
                    .take_while(|observed_index| {
                        self.observed[**observed_index].calibrated_ms <= target_ms + match_ms
                    })
                    .next()
                    .is_some()
                {
                    expected.push(index);
                }
            }
        }
        expected.sort_by(|left, right| {
            self.expected[*left]
                .target_ms
                .total_cmp(&self.expected[*right].target_ms)
                .then(left.cmp(right))
        });
        (expected, observed)
    }

    fn finalize_expected(
        &mut self,
        expected_index: usize,
        watermark_ms: f64,
    ) -> Result<(), IncrementalScoringError> {
        if self.expected[expected_index].confirmed {
            return Ok(());
        }
        let instrument = self.expected[expected_index].hit.instrument;
        let maximum_expected_ms =
            self.expected[expected_index].target_ms + 2.0 * self.config.boundaries().2;
        let (mut expected_indices, observed_indices) =
            self.local_candidates(instrument, watermark_ms, false, Some(maximum_expected_ms));
        if !expected_indices.contains(&expected_index) {
            expected_indices.push(expected_index);
            expected_indices.sort_by(|left, right| {
                self.expected[*left]
                    .target_ms
                    .total_cmp(&self.expected[*right].target_ms)
                    .then(left.cmp(right))
            });
        }
        let plan = self.local_plan(&expected_indices, &observed_indices)?;
        let matched_observed = plan
            .pairs
            .iter()
            .find_map(|(candidate, observed)| (*candidate == expected_index).then_some(*observed));
        let expected = &self.expected[expected_index];
        let match_ms = self.config.boundaries().2;
        let result = if let Some(observed_index) = matched_observed {
            self.observed[observed_index].consumed = true;
            self.dead_observed += 1;
            let observed = &self.observed[observed_index];
            let error = observed.calibrated_ms - expected.target_ms;
            let judgement = self.config.classify(error);
            HitResult {
                expected_id: Some(expected.hit.id.clone()),
                expected_beat: Some(expected.hit.beat),
                expected_timestamp_ms: Some(expected.target_ms),
                observed_ms: Some(observed.hit.timestamp_ms),
                actual_timestamp_ms: Some(observed.hit.timestamp_ms),
                error_ms: Some(error),
                window_ms: match_ms,
                instrument: expected.hit.instrument,
                midi_note: Some(expected.hit.note),
                judgement,
                excellent: judgement == Judgement::Perfect,
                note_score: self.config.note_score(error),
                missed: false,
            }
        } else {
            HitResult {
                expected_id: Some(expected.hit.id.clone()),
                expected_beat: Some(expected.hit.beat),
                expected_timestamp_ms: Some(expected.target_ms),
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: match_ms,
                instrument: expected.hit.instrument,
                midi_note: Some(expected.hit.note),
                judgement: Judgement::Missed,
                excellent: false,
                note_score: 0.0,
                missed: true,
            }
        };
        self.expected[expected_index].confirmed = true;
        self.unsettled = self.unsettled.saturating_sub(1);
        self.advance_expected_cursor(instrument);
        self.confirmed_log.push(result.clone());
        self.expected_results[expected_index] = Some(result);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    fn finalize_invalid_hits(&mut self, watermark_ms: f64) {
        let match_ms = self.config.boundaries().2;
        for index in 0..self.observed.len() {
            let (calibrated_ms, instrument, skip) = {
                let observed = &self.observed[index];
                (
                    observed.calibrated_ms,
                    observed.hit.instrument,
                    observed.consumed
                        || observed.confirmed_invalid
                        || observed.calibrated_ms + 3.0 * match_ms + 0.000_001 >= watermark_ms,
                )
            };
            if skip {
                continue;
            }
            let wrong_instrument =
                self.window_holds_other_instrument(calibrated_ms, instrument, false);
            let observed = &mut self.observed[index];
            observed.confirmed_invalid = true;
            self.dead_observed += 1;
            let result = HitResult {
                expected_id: None,
                expected_beat: None,
                expected_timestamp_ms: None,
                observed_ms: Some(observed.hit.timestamp_ms),
                actual_timestamp_ms: Some(observed.hit.timestamp_ms),
                error_ms: None,
                window_ms: match_ms,
                instrument: observed.hit.instrument,
                midi_note: observed.hit.raw_note,
                judgement: if wrong_instrument {
                    Judgement::WrongInstrument
                } else {
                    Judgement::Extra
                },
                excellent: false,
                note_score: 0.0,
                missed: false,
            };
            self.confirmed_log.push(result.clone());
            self.invalid_results.push(result);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn provisional_feedback(&mut self) -> Result<Vec<ScoringFeedback>, IncrementalScoringError> {
        let mut feedback = Vec::new();
        let mut projected_observed = vec![false; self.observed.len()];
        let mut instruments = Vec::new();
        for observed in &self.observed {
            if !observed.consumed
                && !observed.confirmed_invalid
                && !instruments.contains(&observed.hit.instrument)
            {
                instruments.push(observed.hit.instrument);
            }
        }
        for instrument in instruments {
            let (expected_indices, observed_indices) =
                self.local_candidates(instrument, self.watermark_ms, true, None);
            let plan = self.local_plan(&expected_indices, &observed_indices)?;
            for (expected_index, observed_index) in plan.pairs {
                projected_observed[observed_index] = true;
                let expected = &self.expected[expected_index];
                let observed = &self.observed[observed_index];
                let error = observed.calibrated_ms - expected.target_ms;
                let judgement = self.config.classify(error);
                feedback.push(ScoringFeedback {
                    result: HitResult {
                        expected_id: Some(expected.hit.id.clone()),
                        expected_beat: Some(expected.hit.beat),
                        expected_timestamp_ms: Some(expected.target_ms),
                        observed_ms: Some(observed.hit.timestamp_ms),
                        actual_timestamp_ms: Some(observed.hit.timestamp_ms),
                        error_ms: Some(error),
                        window_ms: self.config.boundaries().2,
                        instrument: expected.hit.instrument,
                        midi_note: Some(expected.hit.note),
                        judgement,
                        excellent: judgement == Judgement::Perfect,
                        note_score: self.config.note_score(error),
                        missed: false,
                    },
                    confirmed: false,
                });
            }
        }
        let match_ms = self.config.boundaries().2;
        for (index, projected) in projected_observed.iter().enumerate() {
            if *projected {
                continue;
            }
            let (calibrated_ms, instrument, timestamp_ms, raw_note) = {
                let observed = &self.observed[index];
                if observed.consumed || observed.confirmed_invalid {
                    continue;
                }
                (
                    observed.calibrated_ms,
                    observed.hit.instrument,
                    observed.hit.timestamp_ms,
                    observed.hit.raw_note,
                )
            };
            let wrong_instrument =
                self.window_holds_other_instrument(calibrated_ms, instrument, true);
            feedback.push(ScoringFeedback {
                result: HitResult {
                    expected_id: None,
                    expected_beat: None,
                    expected_timestamp_ms: None,
                    observed_ms: Some(timestamp_ms),
                    actual_timestamp_ms: Some(timestamp_ms),
                    error_ms: None,
                    window_ms: match_ms,
                    instrument,
                    midi_note: raw_note,
                    judgement: if wrong_instrument {
                        Judgement::WrongInstrument
                    } else {
                        Judgement::Extra
                    },
                    excellent: false,
                    note_score: 0.0,
                    missed: false,
                },
                confirmed: false,
            });
        }
        feedback.sort_by(|left, right| {
            left.result
                .expected_timestamp_ms
                .unwrap_or_else(|| left.result.actual_timestamp_ms.unwrap_or(f64::INFINITY))
                .total_cmp(
                    &right.result.expected_timestamp_ms.unwrap_or_else(|| {
                        right.result.actual_timestamp_ms.unwrap_or(f64::INFINITY)
                    }),
                )
                .then_with(|| left.confirmed.cmp(&right.confirmed).reverse())
        });
        Ok(feedback)
    }

    pub fn feedback(&mut self) -> Result<Vec<ScoringFeedback>, IncrementalScoringError> {
        let mut feedback = self
            .expected_results
            .iter()
            .flatten()
            .cloned()
            .chain(self.invalid_results.iter().cloned())
            .map(|result| ScoringFeedback {
                result,
                confirmed: true,
            })
            .collect::<Vec<_>>();
        feedback.extend(self.provisional_feedback()?);
        Ok(feedback)
    }

    /// Returns newly confirmed results plus the complete current provisional
    /// projection. Confirmed results already returned by this method are not
    /// cloned again, keeping the real-time path independent of attempt length.
    pub fn take_feedback_update(
        &mut self,
    ) -> Result<Vec<ScoringFeedback>, IncrementalScoringError> {
        let mut feedback = self.confirmed_log[self.feedback_cursor..]
            .iter()
            .cloned()
            .map(|result| ScoringFeedback {
                result,
                confirmed: true,
            })
            .collect::<Vec<_>>();
        self.feedback_cursor = self.confirmed_log.len();
        feedback.extend(self.provisional_feedback()?);
        Ok(feedback)
    }

    pub fn finish(&mut self) -> Result<SessionSummary, IncrementalScoringError> {
        let match_ms = self.config.boundaries().2;
        let last_expected = self
            .expected
            .iter()
            .map(|item| item.target_ms)
            .max_by(f64::total_cmp)
            .unwrap_or(self.origin_ms);
        let last_observed = self
            .observed
            .iter()
            .map(|item| item.calibrated_ms)
            .max_by(f64::total_cmp)
            .unwrap_or(self.origin_ms);
        self.advance_event_time(last_expected + 2.0 * match_ms + 0.001)?;
        self.advance_event_time(last_observed + 3.0 * match_ms + 0.001)?;
        Ok(self.summary())
    }

    pub fn summary(&self) -> SessionSummary {
        let results = self
            .expected_results
            .iter()
            .flatten()
            .cloned()
            .chain(self.invalid_results.iter().cloned())
            .collect::<Vec<_>>();
        summary_from_results(self.expected.len(), results)
    }
}

pub fn summary_from_results(expected: usize, results: Vec<HitResult>) -> SessionSummary {
    let matched_results = results
        .iter()
        .filter(|result| result.expected_id.is_some() && result.error_ms.is_some())
        .collect::<Vec<_>>();
    let matched = matched_results.len();
    let missed = expected.saturating_sub(matched);
    let extras = results
        .iter()
        .filter(|result| result.judgement == Judgement::Extra)
        .count();
    let wrong_instrument = results
        .iter()
        .filter(|result| result.judgement == Judgement::WrongInstrument)
        .count();
    let score_sum = matched_results
        .iter()
        .map(|result| result.note_score)
        .sum::<f64>();
    let invalid_penalty = SCORING_INVALID_HIT_PENALTY * (extras + wrong_instrument) as f64;
    let score = (expected > 0).then(|| {
        (((score_sum - invalid_penalty) / expected as f64).clamp(0.0, 100.0) * 10.0).round() / 10.0
    });
    let errors = matched_results
        .iter()
        .filter_map(|result| result.error_ms)
        .collect::<Vec<_>>();
    let mean_abs_error_ms = (!errors.is_empty())
        .then(|| errors.iter().map(|value| value.abs()).sum::<f64>() / errors.len() as f64);
    let signed_mean_error_ms =
        (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64);
    let timing_consistency_ms = signed_mean_error_ms.map(|mean| {
        (errors
            .iter()
            .map(|error| (error - mean).powi(2))
            .sum::<f64>()
            / errors.len() as f64)
            .sqrt()
    });
    SessionSummary {
        score,
        matched,
        expected,
        missed,
        extras,
        wrong_instrument,
        mean_abs_error_ms,
        signed_mean_error_ms,
        timing_consistency_ms,
        scoring_version: SCORING_VERSION.into(),
        results,
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceAward {
    None,
    OneStar,
    TwoStars,
    Completed,
    Mastered,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PerformanceRating {
    pub stars: u8,
    pub award: PerformanceAward,
}

/// Derives the visible achievement tier from a v3 session summary.
///
/// Completion is deliberately attainable without absolute perfection, while
/// gold mastery requires exceptional precision and a clean performance.
pub fn performance_rating(summary: &SessionSummary) -> PerformanceRating {
    let score = summary.score.unwrap_or(0.0);
    let expected = summary.expected;
    let invalid = summary.extras + summary.wrong_instrument;
    let perfect = summary
        .results
        .iter()
        .filter(|result| result.expected_id.is_some())
        .filter(|result| result.judgement == Judgement::Perfect)
        .count();
    let ratio = |count: usize| {
        if expected == 0 {
            0.0
        } else {
            count as f64 / expected as f64
        }
    };

    let short_exercise_mastery = expected < 20 && perfect == expected;
    let long_exercise_mastery = expected >= 20 && ratio(perfect) >= 0.95;
    let mastered = expected > 0
        && score >= 99.0
        && summary.missed == 0
        && invalid == 0
        && (short_exercise_mastery || long_exercise_mastery)
        && summary.mean_abs_error_ms.is_some_and(|value| value <= 25.0)
        && summary
            .timing_consistency_ms
            .is_some_and(|value| value <= 20.0);
    if mastered {
        return PerformanceRating {
            stars: 3,
            award: PerformanceAward::Mastered,
        };
    }

    let completed = expected > 0
        && score >= 95.0
        && ratio(summary.matched) >= 0.98
        && ratio(summary.missed) <= 0.02
        && ratio(invalid) <= 0.01;
    if completed {
        return PerformanceRating {
            stars: 3,
            award: PerformanceAward::Completed,
        };
    }
    if score >= 75.0 {
        PerformanceRating {
            stars: 2,
            award: PerformanceAward::TwoStars,
        }
    } else if score >= 50.0 {
        PerformanceRating {
            stars: 1,
            award: PerformanceAward::OneStar,
        }
    } else {
        PerformanceRating {
            stars: 0,
            award: PerformanceAward::None,
        }
    }
}

pub fn matching_window_ms(hits: &[ExpectedHit], idx: usize, bpm: f64) -> f64 {
    matching_window_ms_with_tempo_map(hits, idx, bpm, &[])
}

pub fn elapsed_ms_at_beat(beat: f64, bpm: f64, tempo_map: &[TempoChange]) -> f64 {
    if tempo_map.is_empty() {
        return beat.max(0.0) * 60_000.0 / bpm.max(1.0);
    }
    let scale = bpm.max(1.0) / tempo_map[0].bpm.max(1.0);
    let mut cursor = 0.0;
    let mut current_bpm = tempo_map[0].bpm * scale;
    let mut elapsed = 0.0;
    for change in tempo_map.iter().skip(1) {
        if change.beat >= beat {
            break;
        }
        if change.beat > cursor {
            elapsed += (change.beat - cursor) * 60_000.0 / current_bpm.max(1.0);
        }
        cursor = change.beat;
        current_bpm = change.bpm * scale;
    }
    elapsed + (beat - cursor).max(0.0) * 60_000.0 / current_bpm.max(1.0)
}

pub fn beat_at_elapsed_ms(elapsed_ms: f64, bpm: f64, tempo_map: &[TempoChange]) -> f64 {
    if tempo_map.is_empty() {
        return elapsed_ms.max(0.0) * bpm.max(1.0) / 60_000.0;
    }
    let scale = bpm.max(1.0) / tempo_map[0].bpm.max(1.0);
    let mut cursor = 0.0;
    let mut current_bpm = tempo_map[0].bpm * scale;
    let mut remaining = elapsed_ms.max(0.0);
    for change in tempo_map.iter().skip(1) {
        let segment_beats = change.beat - cursor;
        if segment_beats <= 0.0 {
            current_bpm = change.bpm * scale;
            continue;
        }
        let segment_ms = segment_beats * 60_000.0 / current_bpm.max(1.0);
        if remaining <= segment_ms {
            return cursor + remaining * current_bpm / 60_000.0;
        }
        remaining -= segment_ms;
        cursor = change.beat;
        current_bpm = change.bpm * scale;
    }
    cursor + remaining * current_bpm / 60_000.0
}

pub fn matching_window_ms_with_tempo_map(
    hits: &[ExpectedHit],
    idx: usize,
    bpm: f64,
    tempo_map: &[TempoChange],
) -> f64 {
    let current = hits[idx].beat;
    let distances = hits
        .iter()
        .enumerate()
        .filter(|(j, h)| *j != idx && h.beat != current)
        .map(|(_, h)| {
            (elapsed_ms_at_beat(h.beat, bpm, tempo_map)
                - elapsed_ms_at_beat(current, bpm, tempo_map))
            .abs()
        })
        .filter(|d| *d > 0.0);
    let nearest = distances.fold(f64::INFINITY, f64::min);
    if nearest.is_finite() {
        DEFAULT_MATCH_MS.min(0.4 * nearest).max(35.0)
    } else {
        DEFAULT_MATCH_MS
    }
}

/// Scores a complete session by replaying it through the authoritative v4
/// event-time engine. This deliberately is not a separate final matcher.
pub fn score_session(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
) -> SessionSummary {
    score_session_with_config(
        expected,
        observed,
        bpm,
        start_ms,
        latency_ms,
        ScoringConfig::default(),
    )
}

pub fn score_session_with_config(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
    config: ScoringConfig,
) -> SessionSummary {
    score_session_with_tempo_map(expected, observed, bpm, start_ms, latency_ms, config, &[])
}

pub fn score_session_with_tempo_map(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
    config: ScoringConfig,
    tempo_map: &[TempoChange],
) -> SessionSummary {
    let mut scorer = IncrementalScorer::new(expected, bpm, start_ms, config, tempo_map);
    let mut order = (0..observed.len()).collect::<Vec<_>>();
    order.sort_by(|left, right| {
        observed[*left]
            .timestamp_ms
            .total_cmp(&observed[*right].timestamp_ms)
            .then(left.cmp(right))
    });
    for observed_index in order {
        let hit = observed[observed_index].clone();
        let calibrated_ms = hit.timestamp_ms - latency_ms;
        // A finite, complete offline session cannot violate the delivery
        // watermark. Non-finite events remain observable as invalid hits by
        // excluding them from matching rather than panicking.
        if calibrated_ms.is_finite() {
            scorer
                .observe_with_arrival(hit, calibrated_ms, observed_index)
                .expect("offline scorer has not advanced its event-time frontier");
        }
    }
    scorer
        .finish()
        .expect("offline scoring exceeded the explicit v4 local-work limit")
}

// Retained only so the checked-in feasibility studies can compare their
// historical v3 baselines after production moves to v4. Application code must
// use IncrementalScorer or the unversioned score_session wrappers above.
#[doc(hidden)]
pub fn score_session_v3_with_tempo_map(
    expected: &[ExpectedHit],
    observed: &[ObservedHit],
    bpm: f64,
    start_ms: f64,
    latency_ms: f64,
    config: ScoringConfig,
    tempo_map: &[TempoChange],
) -> SessionSummary {
    #[derive(Clone, Copy, Default)]
    enum Action {
        #[default]
        Done,
        SkipExpected,
        SkipObserved,
        Match,
    }
    #[derive(Clone, Copy, Default)]
    struct Plan {
        matched: usize,
        exact: usize,
        error: f64,
        action: Action,
    }
    fn preferred(candidate: Plan, current: Plan) -> bool {
        candidate.matched > current.matched
            || (candidate.matched == current.matched
                && (candidate.exact > current.exact
                    || (candidate.exact == current.exact
                        && (candidate.error < current.error
                            || (candidate.error == current.error
                                && matches!(candidate.action, Action::Match)
                                && !matches!(current.action, Action::Match))))))
    }

    let match_ms = config.boundaries().2;
    let mut used = vec![false; observed.len()];
    let mut matches = vec![None; expected.len()];
    let mut instruments = Vec::new();
    for hit in expected {
        if !instruments.contains(&hit.instrument) {
            instruments.push(hit.instrument);
        }
    }
    for instrument in instruments {
        let mut expected_order = expected
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| (hit.instrument == instrument).then_some(index))
            .collect::<Vec<_>>();
        expected_order.sort_by(|left, right| {
            expected[*left]
                .beat
                .total_cmp(&expected[*right].beat)
                .then(left.cmp(right))
        });
        let mut observed_order = observed
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| (hit.instrument == instrument).then_some(index))
            .collect::<Vec<_>>();
        observed_order.sort_by(|left, right| {
            observed[*left]
                .timestamp_ms
                .total_cmp(&observed[*right].timestamp_ms)
                .then(left.cmp(right))
        });
        let rows = expected_order.len();
        let columns = observed_order.len();
        let mut plans = vec![vec![Plan::default(); columns + 1]; rows + 1];
        for row in (0..rows).rev() {
            for column in (0..columns).rev() {
                let mut best = Plan {
                    action: Action::SkipExpected,
                    ..plans[row + 1][column]
                };
                let skip = Plan {
                    action: Action::SkipObserved,
                    ..plans[row][column + 1]
                };
                if preferred(skip, best) {
                    best = skip;
                }
                let expected_index = expected_order[row];
                let observed_index = observed_order[column];
                let target =
                    start_ms + elapsed_ms_at_beat(expected[expected_index].beat, bpm, tempo_map);
                let error = observed[observed_index].timestamp_ms - latency_ms - target;
                if error.is_finite() && error.abs() <= match_ms {
                    let child = plans[row + 1][column + 1];
                    let matched = Plan {
                        matched: child.matched + 1,
                        exact: child.exact
                            + usize::from(
                                observed[observed_index].raw_note
                                    == Some(expected[expected_index].note),
                            ),
                        error: child.error + error.abs(),
                        action: Action::Match,
                    };
                    if preferred(matched, best) {
                        best = matched;
                    }
                }
                plans[row][column] = best;
            }
        }
        let (mut row, mut column) = (0, 0);
        while row < rows && column < columns {
            match plans[row][column].action {
                Action::SkipExpected => row += 1,
                Action::SkipObserved => column += 1,
                Action::Match => {
                    let expected_index = expected_order[row];
                    let observed_index = observed_order[column];
                    let target = start_ms
                        + elapsed_ms_at_beat(expected[expected_index].beat, bpm, tempo_map);
                    matches[expected_index] = Some((
                        observed_index,
                        observed[observed_index].timestamp_ms - latency_ms - target,
                    ));
                    used[observed_index] = true;
                    row += 1;
                    column += 1;
                }
                Action::Done => break,
            }
        }
    }

    let mut results = Vec::with_capacity(expected.len() + observed.len());
    for (index, hit) in expected.iter().enumerate() {
        let target = start_ms + elapsed_ms_at_beat(hit.beat, bpm, tempo_map);
        if let Some((observed_index, error)) = matches[index] {
            let judgement = config.classify(error);
            results.push(HitResult {
                expected_id: Some(hit.id.clone()),
                expected_beat: Some(hit.beat),
                expected_timestamp_ms: Some(target),
                observed_ms: Some(observed[observed_index].timestamp_ms),
                actual_timestamp_ms: Some(observed[observed_index].timestamp_ms),
                error_ms: Some(error),
                window_ms: match_ms,
                instrument: hit.instrument,
                midi_note: Some(hit.note),
                judgement,
                excellent: judgement == Judgement::Perfect,
                note_score: config.note_score(error),
                missed: false,
            });
        } else {
            results.push(HitResult {
                expected_id: Some(hit.id.clone()),
                expected_beat: Some(hit.beat),
                expected_timestamp_ms: Some(target),
                observed_ms: None,
                actual_timestamp_ms: None,
                error_ms: None,
                window_ms: match_ms,
                instrument: hit.instrument,
                midi_note: Some(hit.note),
                judgement: Judgement::Missed,
                excellent: false,
                note_score: 0.0,
                missed: true,
            });
        }
    }
    for (index, hit) in observed.iter().enumerate() {
        if used[index] {
            continue;
        }
        let wrong = expected.iter().any(|candidate| {
            candidate.instrument != hit.instrument
                && (hit.timestamp_ms
                    - latency_ms
                    - (start_ms + elapsed_ms_at_beat(candidate.beat, bpm, tempo_map)))
                .abs()
                    <= match_ms
        });
        results.push(HitResult {
            expected_id: None,
            expected_beat: None,
            expected_timestamp_ms: None,
            observed_ms: Some(hit.timestamp_ms),
            actual_timestamp_ms: Some(hit.timestamp_ms),
            error_ms: None,
            window_ms: 0.0,
            instrument: hit.instrument,
            midi_note: hit.raw_note,
            judgement: if wrong {
                Judgement::WrongInstrument
            } else {
                Judgement::Extra
            },
            excellent: false,
            note_score: 0.0,
            missed: false,
        });
    }
    let mut summary = summary_from_results(expected.len(), results);
    summary.scoring_version = "v3".into();
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    fn obs(ms: f64, instrument: Instrument) -> ObservedHit {
        ObservedHit {
            timestamp_ms: ms,
            instrument,
            articulation: Articulation::Unspecified,
            velocity: 100,
            source: InputSource::Demo,
            raw_note: None,
            raw_channel: None,
        }
    }

    #[test]
    fn perfect_is_100_and_deterministic() {
        let e = paradiddle();
        let o: Vec<_> = e
            .hits
            .iter()
            .map(|h| obs(h.beat * 1000.0, Instrument::Snare))
            .collect();
        let a = score_session(&e.hits, &o, 60.0, 0.0, 0.0);
        let b = score_session(&e.hits, &o, 60.0, 0.0, 0.0);
        assert_eq!(a.score, Some(100.0));
        assert_eq!(a, b);
        assert_eq!(a.scoring_version, SCORING_VERSION);
    }
    #[test]
    fn early_late_and_missing_extra_classify() {
        let e = paradiddle();
        let mut o = vec![obs(-61.0, Instrument::Snare), obs(561.0, Instrument::Snare)];
        o.push(obs(9_999.0, Instrument::Snare));
        let s = score_session(&e.hits[..3], &o, 60.0, 0.0, 0.0);
        assert_eq!(s.results[0].judgement, Judgement::Early);
        assert_eq!(s.results[1].judgement, Judgement::Late);
        assert_eq!(s.missed, 1);
        assert_eq!(s.extras, 1);
        assert!(s.score.unwrap() < 100.0);
    }
    #[test]
    fn wrong_instrument_never_matches() {
        let e = paradiddle();
        let s = score_session(&e.hits[..1], &[obs(0.0, Instrument::Kick)], 60.0, 0.0, 0.0);
        assert_eq!(s.matched, 0);
        assert_eq!(s.wrong_instrument, 1);

        let mut closed_hat = e.hits[0].clone();
        closed_hat.instrument = Instrument::ClosedHat;
        closed_hat.articulation = Articulation::Closed;
        closed_hat.note = 42;
        let open = score_session(
            &[closed_hat],
            &[obs(0.0, Instrument::OpenHat)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(open.matched, 0);
        assert_eq!(open.wrong_instrument, 1);
    }
    #[test]
    fn pedal_hi_hat_identities_match_without_matching_other_drums() {
        // GM44 parses as a closed-hat strike with pedal articulation.
        let mut expected = paradiddle().hits[0].clone();
        expected.instrument = Instrument::ClosedHat;
        expected.articulation = Articulation::Pedal;
        expected.note = 44;
        let mut pedal = obs(0.0, Instrument::PedalHat);
        pedal.articulation = Articulation::Pedal;
        let matched = score_session(&[expected.clone()], &[pedal.clone()], 60.0, 0.0, 0.0);
        assert_eq!(matched.matched, 1);
        assert_eq!(matched.wrong_instrument, 0);
        assert_eq!(matched.missed, 0);

        // The reverse identity is equivalent too: a stored `pedal_hat`
        // expected note accepts the GM44 closed-hat/pedal strike.
        let mut stored_pedal = expected.clone();
        stored_pedal.instrument = Instrument::PedalHat;
        let mut gm44 = obs(0.0, Instrument::ClosedHat);
        gm44.articulation = Articulation::Pedal;
        let reverse = score_session(&[stored_pedal], &[gm44], 60.0, 0.0, 0.0);
        assert_eq!(reverse.matched, 1);
        assert_eq!(reverse.wrong_instrument, 0);

        // A genuinely different cymbal remains a wrong instrument.
        let wrong = score_session(
            &[expected],
            &[obs(0.0, Instrument::OpenHat)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(wrong.matched, 0);
        assert_eq!(wrong.wrong_instrument, 1);
        assert_eq!(wrong.missed, 1);
    }
    #[test]
    fn close_hits_are_not_double_matched() {
        let e = paradiddle();
        let s = score_session(&e.hits[..2], &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
        assert_eq!(s.matched, 1);
        assert_eq!(s.missed, 1);
    }
    #[test]
    fn note_on_zero_is_ignored_and_lyrics_align() {
        let bytes = fixture(false);
        let e = parse_midi(&bytes, "test.mid", None).unwrap();
        assert_eq!(e.hits.len(), 2);
        assert_eq!(e.hits[0].hand, Hand::R);
        assert_eq!(e.hits[1].hand, Hand::L);
    }
    #[test]
    fn imported_kit_midi_preserves_instruments_articulations_and_simultaneous_notes() {
        let bytes = kit_fixture(&[(0, 35), (0, 38), (0, 42), (240, 44), (240, 46), (240, 40)]);
        let exercise = parse_midi(&bytes, "kit.mid", None).unwrap();
        assert_eq!(
            exercise
                .hits
                .iter()
                .map(|hit| (hit.tick, hit.note, hit.instrument, hit.articulation))
                .collect::<Vec<_>>(),
            vec![
                (0, 35, Instrument::Kick, Articulation::Center),
                (0, 38, Instrument::Snare, Articulation::Center),
                (0, 42, Instrument::ClosedHat, Articulation::Closed),
                (240, 44, Instrument::ClosedHat, Articulation::Pedal),
                (480, 46, Instrument::OpenHat, Articulation::Open),
                (720, 40, Instrument::Snare, Articulation::Center),
            ]
        );
    }
    #[test]
    fn imported_midi_preserves_sha256_hash_and_id() {
        let bytes = include_bytes!("../../../tests/fixtures/retired-rudiment-midi/01_roll.mid");
        let exercise = parse_midi(bytes, "reference.mid", None).unwrap();
        let renamed = parse_midi(bytes, "renamed.mid", Some(exercise.selected_track)).unwrap();

        assert_eq!(
            exercise.content_hash,
            "eed470e0d21d9d73bd083dd30d6178aa9a5bb1a6bc0f70d3585e71ceaa5ba417"
        );
        assert_eq!(exercise.id, "import-eed470e0d21d");
        assert_eq!(renamed.content_hash, exercise.content_hash);
        assert_eq!(renamed.id, exercise.id);
    }
    #[test]
    fn corrupt_midi_is_rejected() {
        assert!(parse_midi(b"MThd\0", "bad.mid", None).is_err());
    }
    fn minimal_midi(
        timing: Timing,
        metadata: Option<MetaMessage<'static>>,
        include_note: bool,
    ) -> Vec<u8> {
        use midly::{
            Header, TrackEvent,
            num::{u4, u7, u28},
        };
        let mut track = Vec::new();
        if let Some(message) = metadata {
            track.push(TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(message),
            });
        }
        if include_note {
            track.extend([
                TrackEvent {
                    delta: u28::new(0),
                    kind: TrackEventKind::Midi {
                        channel: u4::new(9),
                        message: MidiMessage::NoteOn {
                            key: u7::new(38),
                            vel: u7::new(100),
                        },
                    },
                },
                TrackEvent {
                    delta: u28::new(120),
                    kind: TrackEventKind::Midi {
                        channel: u4::new(9),
                        message: MidiMessage::NoteOff {
                            key: u7::new(38),
                            vel: u7::new(0),
                        },
                    },
                },
            ]);
        }
        track.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header::new(Format::SingleTrack, timing),
            tracks: vec![track],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        bytes
    }
    #[test]
    fn parser_rejects_unsafe_sizes_and_invalid_timing_metadata() {
        use midly::num::{u15, u24};

        assert!(matches!(
            parse_midi(&vec![0; MAX_MIDI_FILE_BYTES], "limit.mid", None),
            Err(MidiError::Parse(_))
        ));
        assert!(matches!(
            parse_midi(&vec![0; MAX_MIDI_FILE_BYTES + 1], "large.mid", None),
            Err(MidiError::FileTooLarge)
        ));
        assert!(matches!(
            parse_midi(
                &minimal_midi(Timing::Metrical(u15::new(0)), None, true),
                "zero-ppq.mid",
                None
            ),
            Err(MidiError::InvalidPpq)
        ));
        assert!(matches!(
            parse_midi(
                &minimal_midi(
                    Timing::Metrical(u15::new(480)),
                    Some(MetaMessage::Tempo(u24::new(0))),
                    true
                ),
                "zero-tempo.mid",
                None
            ),
            Err(MidiError::InvalidTempo)
        ));
        assert!(matches!(
            parse_midi(
                &minimal_midi(
                    Timing::Metrical(u15::new(480)),
                    Some(MetaMessage::TimeSignature(4, 8, 24, 8)),
                    true
                ),
                "invalid-meter.mid",
                None
            ),
            Err(MidiError::InvalidMeter)
        ));
        assert!(matches!(
            parse_midi(
                &minimal_midi(Timing::Metrical(u15::new(480)), None, false),
                "empty.mid",
                None
            ),
            Err(MidiError::NoNotes)
        ));
    }
    #[test]
    fn parser_rejects_pathological_event_counts_before_processing_notes() {
        use midly::{
            Header, TrackEvent,
            num::{u4, u7, u15, u28},
        };

        let mut track = Vec::with_capacity(100_001);
        for _ in 0..100_000 {
            track.push(TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            });
        }
        track.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(u15::new(480))),
            tracks: vec![track],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();

        assert!(matches!(
            parse_midi(&bytes, "event-bomb.mid", None),
            Err(MidiError::TooManyEvents)
        ));
    }
    #[test]
    fn ambiguous_lyrics_are_not_guessed() {
        let e = parse_midi(&fixture(true), "ambiguous.mid", None).unwrap();
        assert!(e.hits.iter().all(|h| h.hand == Hand::Unknown));
        assert!(e.warnings.iter().any(|w| w.contains("ambiguous")));
    }
    #[test]
    fn simultaneous_notes_pair_positional_sticking_and_foot_labels() {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u24, u28},
        };
        let note = |key: u8, delta: u28| TrackEvent {
            delta,
            kind: TrackEventKind::Midi {
                channel: u4::new(9),
                message: MidiMessage::NoteOn {
                    key: u7::new(key),
                    vel: u7::new(90),
                },
            },
        };
        let lyric = |text: &'static [u8], delta: u28| TrackEvent {
            delta,
            kind: TrackEventKind::Meta(MetaMessage::Lyric(text)),
        };
        let note_off = |key: u8, delta: u28| TrackEvent {
            delta,
            kind: TrackEventKind::Midi {
                channel: u4::new(9),
                message: MidiMessage::NoteOff {
                    key: u7::new(key),
                    vel: u7::new(0),
                },
            },
        };
        // Hi-hat (R) and snare (L) on the same tick, then a labelled foot
        // stroke on its own tick.
        let track = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(500_000))),
            },
            lyric(b"R", u28::new(0)),
            note(42, u28::new(0)),
            lyric(b"L", u28::new(0)),
            note(38, u28::new(0)),
            note_off(42, u28::new(120)),
            note_off(38, u28::new(0)),
            lyric(b"F", u28::new(360)),
            note(36, u28::new(0)),
            note_off(36, u28::new(120)),
        ];
        let smf = Smf {
            header: Header::new(Format::SingleTrack, Timing::Metrical(480.into())),
            tracks: vec![track],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let e = parse_midi(&bytes, "simultaneous.mid", None).unwrap();
        assert_eq!(
            e.hits.iter().map(|h| (h.note, h.hand)).collect::<Vec<_>>(),
            vec![(42, Hand::R), (38, Hand::L), (36, Hand::Unknown)]
        );
        assert!(
            e.warnings.is_empty(),
            "unexpected warnings: {:?}",
            e.warnings
        );
    }
    #[test]
    fn bundled_paradiddle_model_has_expected_grid_and_sticking() {
        let e = paradiddle();
        assert_eq!(e.hits.len(), 32);
        assert_eq!((e.meter_numerator, e.meter_denominator), (4, 4));
        assert!((e.tempo_bpm - 60.0).abs() < 0.01);
        let expected = [
            Hand::R,
            Hand::L,
            Hand::R,
            Hand::R,
            Hand::L,
            Hand::R,
            Hand::L,
            Hand::L,
        ];
        assert_eq!(
            &e.hits[..8].iter().map(|hit| hit.hand).collect::<Vec<_>>(),
            &expected
        );
        assert!((e.hits[1].beat - 0.5).abs() < f64::EPSILON);
        assert!(e.hits[0].accent);
        assert_eq!(e.hits[0].channel, 9);
    }

    #[test]
    fn public_domain_rudiment_library_matches_reference_manifest() {
        type ReferenceFixture = (
            &'static str,
            &'static [u8],
            usize,
            usize,
            usize,
            usize,
            usize,
        );
        let fixtures: [ReferenceFixture; 11] = [
            (
                "Roll.mid",
                include_bytes!("../../../tests/fixtures/retired-rudiment-midi/01_roll.mid"),
                64,
                4,
                0,
                8,
                0,
            ),
            (
                "Mother or 5 S. Roll.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/02_mother_or_5_s_roll.mid"
                ),
                40,
                4,
                0,
                8,
                0,
            ),
            (
                "7 Stroke Roll.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/03_7_stroke_roll.mid"
                ),
                56,
                4,
                0,
                8,
                0,
            ),
            (
                "9 Stroke Roll.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/04_9_stroke_roll.mid"
                ),
                36,
                4,
                0,
                4,
                0,
            ),
            (
                "Hard Flams.mid",
                include_bytes!("../../../tests/fixtures/retired-rudiment-midi/05_hard_flams.mid"),
                64,
                4,
                32,
                32,
                0,
            ),
            (
                "Single Paradiddle.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/06_single_paradiddle.mid"
                ),
                64,
                4,
                0,
                16,
                0,
            ),
            (
                "Double Paradiddle.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/07_double_paradiddle.mid"
                ),
                48,
                4,
                0,
                8,
                48,
            ),
            (
                "Flam Paradiddle.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/08_flam_paradiddle.mid"
                ),
                80,
                4,
                16,
                16,
                0,
            ),
            (
                "Single Drag.mid",
                include_bytes!("../../../tests/fixtures/retired-rudiment-midi/09_single_drag.mid"),
                96,
                4,
                64,
                16,
                0,
            ),
            (
                "Single Rotamacue.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/10_single_rotamacue.mid"
                ),
                80,
                4,
                32,
                16,
                48,
            ),
            (
                "The Drummers Call — Advanced Study.mid",
                include_bytes!(
                    "../../../tests/fixtures/retired-rudiment-midi/11_advanced_the_drummers_call_study.mid"
                ),
                122,
                8,
                32,
                29,
                24,
            ),
        ];

        for (name, bytes, note_count, bars, grace_count, accent_count, tuplet_count) in fixtures {
            let exercise = parse_midi(bytes, name, None).unwrap();
            assert_eq!(exercise.hits.len(), note_count, "{name}");
            assert_eq!(
                exercise.hits.iter().filter(|hit| hit.grace).count(),
                grace_count,
                "{name}"
            );
            assert_eq!(
                exercise.hits.iter().filter(|hit| hit.accent).count(),
                accent_count,
                "{name}"
            );
            assert_eq!(
                exercise
                    .hits
                    .iter()
                    .filter(
                        |hit| !hit.grace && (hit.notation_duration_beats - 1.0 / 3.0).abs() < 0.01
                    )
                    .count(),
                tuplet_count,
                "{name}"
            );
            assert!(
                exercise.hits.iter().all(|hit| hit.hand != Hand::Unknown),
                "{name}"
            );
            assert!(exercise.hits.iter().all(|hit| hit.note == 38), "{name}");
            assert!((exercise.tempo_bpm - 72.0).abs() < 0.01, "{name}");
            assert!(
                exercise.hits.last().unwrap().beat >= (bars - 1) as f64 * 4.0,
                "{name}"
            );
            assert!(
                exercise.hits.last().unwrap().beat < bars as f64 * 4.0,
                "{name}"
            );
            assert!(
                exercise.warnings.is_empty(),
                "{name}: {:?}",
                exercise.warnings
            );
        }
    }
    #[test]
    fn fundamental_catalogue_matches_specification() {
        type FundamentalFixture = (
            &'static str,
            &'static [u8],
            usize,
            usize,
            usize,
            usize,
            usize,
            usize,
        );
        // (name, bytes, bars, total notes, snare, kick, hats, toms)
        let fixtures: [FundamentalFixture; 17] = [
            (
                "Singles — Quarters.mid",
                include_bytes!("../../../web/public/exercises/rudiments/f01_singles_quarters.mid"),
                4,
                16,
                16,
                0,
                0,
                0,
            ),
            (
                "Singles — Eighths.mid",
                include_bytes!("../../../web/public/exercises/rudiments/f02_singles_eighths.mid"),
                4,
                32,
                32,
                0,
                0,
                0,
            ),
            (
                "Singles — Triplets.mid",
                include_bytes!("../../../web/public/exercises/rudiments/f03_singles_triplets.mid"),
                4,
                48,
                48,
                0,
                0,
                0,
            ),
            (
                "Singles — Sixteenths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f04_singles_sixteenths.mid"
                ),
                4,
                64,
                64,
                0,
                0,
                0,
            ),
            (
                "Doubles — Eighths.mid",
                include_bytes!("../../../web/public/exercises/rudiments/f05_doubles_eighths.mid"),
                4,
                32,
                32,
                0,
                0,
                0,
            ),
            (
                "Doubles — Sixteenths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f06_doubles_sixteenths.mid"
                ),
                4,
                64,
                64,
                0,
                0,
                0,
            ),
            (
                "Singles with Kick — Quarters.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f07_singles_kick_quarters.mid"
                ),
                8,
                64,
                32,
                32,
                0,
                0,
            ),
            (
                "Singles with Kick — Eighths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f08_singles_kick_eighths.mid"
                ),
                8,
                96,
                64,
                32,
                0,
                0,
            ),
            (
                "Singles with Kick — Triplets.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f09_singles_kick_triplets.mid"
                ),
                8,
                128,
                96,
                32,
                0,
                0,
            ),
            (
                "Singles with Kick — Sixteenths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f10_singles_kick_sixteenths.mid"
                ),
                8,
                160,
                128,
                32,
                0,
                0,
            ),
            (
                "Accent Displacement — Eighths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f11_accent_displacement_eighths.mid"
                ),
                4,
                32,
                32,
                0,
                0,
                0,
            ),
            (
                "Accent Displacement — Sixteenths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f12_accent_displacement_sixteenths.mid"
                ),
                4,
                64,
                64,
                0,
                0,
                0,
            ),
            (
                "Accent and Ghost Control.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f13_accent_ghost_control.mid"
                ),
                4,
                64,
                64,
                0,
                0,
                0,
            ),
            (
                "Basic Groove — Quarters.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f14_basic_groove_quarters.mid"
                ),
                8,
                64,
                16,
                16,
                32,
                0,
            ),
            (
                "Basic Groove — Eighths.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f15_basic_groove_eighths.mid"
                ),
                8,
                96,
                16,
                16,
                64,
                0,
            ),
            (
                "Basic Groove — Moving Kick.mid",
                include_bytes!(
                    "../../../web/public/exercises/rudiments/f16_basic_groove_moving_kick.mid"
                ),
                8,
                112,
                16,
                32,
                64,
                0,
            ),
            (
                "Groove and Fill.mid",
                include_bytes!("../../../web/public/exercises/rudiments/f17_groove_and_fill.mid"),
                8,
                88,
                16,
                12,
                48,
                12,
            ),
        ];

        for (name, bytes, bars, total, snare, kick, hats, toms) in fixtures {
            let e = parse_midi(bytes, name, None).unwrap();
            assert_eq!(e.hits.len(), total, "{name}");
            assert_eq!(
                e.hits.iter().filter(|h| h.note == 38).count(),
                snare,
                "{name}"
            );
            assert_eq!(
                e.hits.iter().filter(|h| h.note == 36).count(),
                kick,
                "{name}"
            );
            assert_eq!(
                e.hits.iter().filter(|h| h.note == 42).count(),
                hats,
                "{name}"
            );
            assert_eq!(
                e.hits
                    .iter()
                    .filter(|h| matches!(h.note, 50 | 47 | 43))
                    .count(),
                toms,
                "{name}"
            );
            // 60 BPM, 4/4, PPQ 480; content stays inside the documented bars.
            assert!((e.tempo_bpm - 60.0).abs() < 0.01, "{name}");
            assert_eq!(e.ticks_per_beat, 480, "{name}");
            assert_eq!((e.meter_numerator, e.meter_denominator), (4, 4), "{name}");
            assert!(
                e.hits.last().unwrap().beat >= (bars - 1) as f64 * 4.0,
                "{name}"
            );
            assert!(e.hits.last().unwrap().beat < bars as f64 * 4.0, "{name}");
            // Hand strokes carry explicit R/L metadata; kick strokes stay
            // unlabelled and must not receive a hand.
            for hit in &e.hits {
                let hand_instrument = hit.note != 36;
                if hand_instrument {
                    assert_ne!(hit.hand, Hand::Unknown, "{name} hit {}", hit.id);
                } else {
                    assert_eq!(hit.hand, Hand::Unknown, "{name} hit {}", hit.id);
                }
            }
            assert!(e.warnings.is_empty(), "{name}: {:?}", e.warnings);
        }
    }
    #[test]
    fn fundamental_reference_snare_kick_pattern_matches_specification() {
        let e = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f08_singles_kick_eighths.mid"),
            "Singles with Kick — Eighths.mid",
            None,
        )
        .unwrap();
        let snare: Vec<_> = e.hits.iter().filter(|h| h.note == 38).collect();
        let kick: Vec<_> = e.hits.iter().filter(|h| h.note == 36).collect();
        assert_eq!(snare.len(), 64);
        assert_eq!(kick.len(), 32);
        // Reference exercise: every stroke at velocity 90, no accents or ghosts.
        assert!(snare.iter().all(|h| h.velocity == 90 && !h.accent));
        assert!(kick.iter().all(|h| h.velocity == 90 && !h.accent));
        // Missing R/L sticking restored on the snare: continuous alternation.
        for (index, hit) in snare.iter().enumerate() {
            assert_eq!(
                hit.hand,
                if index % 2 == 0 { Hand::R } else { Hand::L },
                "snare {index}"
            );
        }
        // The kick lands on every beat and always coincides with an R snare.
        for (index, hit) in kick.iter().enumerate() {
            assert_eq!(hit.tick, index as u64 * 480, "kick {index}");
            let mate = snare.iter().find(|h| h.tick == hit.tick).unwrap();
            assert_eq!(mate.hand, Hand::R, "kick {index}");
            assert!(!mate.accent);
        }
        // Two snare strokes per beat, evenly spaced.
        for pair in snare.windows(2) {
            assert_eq!(pair[1].tick - pair[0].tick, 240);
        }
    }
    // Issue 120 acceptance: the corrected fundamentals carry explicit
    // deterministic content — RRLL eighth-note doubles and the moving kick on
    // 1, the and-of-2, 3 and the and-of-4 (ticks 0, 720, 960, 1680 per bar).
    #[test]
    fn doubles_eighths_use_rrll_groups() {
        let e = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f05_doubles_eighths.mid"),
            "Doubles — Eighths.mid",
            None,
        )
        .unwrap();
        assert_eq!(e.hits.len(), 32, "32 snare strokes");
        let hands: Vec<_> = e.hits.iter().map(|h| h.hand).collect();
        for group in hands.chunks(4) {
            assert_eq!(
                group,
                &[Hand::R, Hand::R, Hand::L, Hand::L][..],
                "doubles group"
            );
        }
        // Eighth-note spacing: one stroke pair every beat, 240 ticks apart.
        for pair in e.hits.windows(2) {
            assert_eq!(pair[1].tick - pair[0].tick, 240);
        }
    }

    #[test]
    fn moving_kick_lands_on_1_and_of_2_3_and_of_4_in_every_bar() {
        let e = parse_midi(
            include_bytes!(
                "../../../web/public/exercises/rudiments/f16_basic_groove_moving_kick.mid"
            ),
            "Basic Groove — Moving Kick.mid",
            None,
        )
        .unwrap();
        let kick_ticks: Vec<u64> = e
            .hits
            .iter()
            .filter(|h| h.note == 36)
            .map(|h| h.tick)
            .collect();
        assert_eq!(kick_ticks.len(), 32, "four kicks per bar over eight bars");
        for bar in 0..8u64 {
            let offset = bar * 1920;
            assert_eq!(
                &kick_ticks[(bar * 4) as usize..((bar + 1) * 4) as usize],
                &[offset, offset + 720, offset + 960, offset + 1680],
                "bar {bar}"
            );
        }
    }

    #[test]
    fn fundamental_sticking_and_dynamic_patterns_match_specification() {
        // Doubles: RRLL groups.
        let e = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f06_doubles_sixteenths.mid"),
            "Doubles — Sixteenths.mid",
            None,
        )
        .unwrap();
        let hands: Vec<_> = e.hits.iter().map(|h| h.hand).collect();
        for group in hands.chunks(4) {
            assert_eq!(
                group,
                &[Hand::R, Hand::R, Hand::L, Hand::L][..],
                "doubles group"
            );
        }
        assert!(e.hits.iter().all(|h| h.velocity == 80 && !h.accent));

        // Accent and ghost control: accents on beat starts, ghosts elsewhere,
        // lead hand alternating by bar.
        let e = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f13_accent_ghost_control.mid"),
            "Accent and Ghost Control.mid",
            None,
        )
        .unwrap();
        assert_eq!(
            e.hits.iter().filter(|h| h.accent).count(),
            16,
            "accent count"
        );
        assert_eq!(
            e.hits.iter().filter(|h| h.velocity == 45).count(),
            48,
            "ghost count"
        );
        for (index, hit) in e.hits.iter().enumerate() {
            let bar = index / 16;
            let lead_r = bar % 2 == 0;
            let expected = if (index % 2 == 0) == lead_r {
                Hand::R
            } else {
                Hand::L
            };
            assert_eq!(hit.hand, expected, "accent/ghost {index}");
        }

        // Groove and fill: the fill bars contain only snare and toms, with the
        // alternating tom order snare, high, mid, floor.
        let e = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f17_groove_and_fill.mid"),
            "Groove and Fill.mid",
            None,
        )
        .unwrap();
        for bar in [3usize, 7] {
            let fill: Vec<_> = e
                .hits
                .iter()
                .filter(|h| h.tick >= (bar * 1920) as u64 && h.tick < ((bar + 1) * 1920) as u64)
                .collect();
            assert_eq!(fill.len(), 8, "fill bar {bar}");
            assert!(
                fill.iter().all(|h| matches!(h.note, 38 | 50 | 47 | 43)),
                "fill bar {bar} must only use snare and toms"
            );
            let order: Vec<u8> = fill.iter().map(|h| h.note).collect();
            assert_eq!(order, [38, 38, 50, 50, 47, 47, 43, 43], "fill bar {bar}");
        }
        // No other hits during the fill: kick and hats only in groove bars.
        for bar in [3usize, 7] {
            assert!(
                e.hits
                    .iter()
                    .filter(|h| h.tick >= (bar * 1920) as u64 && h.tick < ((bar + 1) * 1920) as u64)
                    .all(|h| h.note != 36 && h.note != 42),
                "fill bar {bar}"
            );
        }
    }
    #[test]
    fn smf1_multitrack_uses_absolute_deltas_and_metadata() {
        let bytes = parallel_fixture((3, 2));
        let e = parse_midi(&bytes, "parallel.mid", None).unwrap();
        assert_eq!(e.track_names, vec!["Conductor", "Drums", "Other"]);
        assert_eq!(e.playable_tracks.len(), 1);
        assert_eq!(e.playable_tracks[0].index, 1);
        assert_eq!(
            e.playable_tracks[0].instruments,
            vec![Instrument::Snare, Instrument::Kick, Instrument::ClosedHat]
        );
        assert_eq!(e.selected_track, 1);
        assert_eq!((e.meter_numerator, e.meter_denominator), (3, 4));
        assert!((e.tempo_bpm - 100.0).abs() < 0.01);
        assert_eq!(e.tempo_map.len(), 2);
        assert!((e.tempo_map[1].beat - 1.0).abs() < f64::EPSILON);
        assert!((e.tempo_map[1].bpm - 150.0).abs() < 0.01);
        assert_eq!(
            e.hits.iter().map(|hit| hit.tick).collect::<Vec<_>>(),
            vec![0, 240, 720]
        );
        assert_eq!(
            e.hits.iter().map(|hit| hit.instrument).collect::<Vec<_>>(),
            vec![Instrument::Kick, Instrument::Snare, Instrument::ClosedHat]
        );
        assert_eq!(
            e.hits.iter().map(|hit| hit.hand).collect::<Vec<_>>(),
            vec![Hand::R, Hand::L, Hand::R]
        );
        assert!(
            !e.warnings
                .iter()
                .any(|warning| warning.contains("no aligned R/L"))
        );
        assert!(
            !e.warnings
                .iter()
                .any(|warning| warning.contains("Multiple note tracks"))
        );
        let other = parse_midi(&bytes, "parallel.mid", Some(2)).unwrap();
        assert_eq!(other.selected_track, 2);
    }
    #[test]
    fn imported_meter_uses_first_chronological_signature_and_warns_on_changes() {
        use midly::{
            Header, TrackEvent,
            num::{u4, u7, u28},
        };
        let conductor = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)),
            },
            TrackEvent {
                delta: u28::new(960),
                kind: TrackEventKind::Meta(MetaMessage::TimeSignature(3, 2, 24, 8)),
            },
        ];
        // This track comes after the conductor in file order, but its meter
        // event is earlier than the conductor's later change.
        let drums = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(480),
                kind: TrackEventKind::Meta(MetaMessage::TimeSignature(6, 3, 24, 8)),
            },
        ];
        let smf = Smf {
            header: Header::new(Format::Parallel, Timing::Metrical(480.into())),
            tracks: vec![conductor, drums],
        };
        let mut bytes = Vec::new();
        smf.write_std(&mut bytes).unwrap();
        let exercise = parse_midi(&bytes, "changing-meter.mid", None).unwrap();
        assert_eq!(
            (exercise.meter_numerator, exercise.meter_denominator),
            (4, 4)
        );
        assert!(
            exercise
                .warnings
                .iter()
                .any(|warning| warning.contains("time signature changes"))
        );
    }
    #[test]
    fn format_zero_with_channel_ten_ignores_melodic_channels() {
        let exercise = parse_midi(&mixed_format_zero_fixture(), "mixed.mid", None).unwrap();
        assert_eq!(exercise.hits.len(), 2);
        assert!(exercise.hits.iter().all(|hit| hit.channel == 9));
        assert_eq!(
            exercise
                .hits
                .iter()
                .map(|hit| hit.instrument)
                .collect::<Vec<_>>(),
            vec![Instrument::Snare, Instrument::Kick]
        );
        assert_eq!(exercise.playable_tracks.len(), 1);
        assert!(
            !exercise.playable_tracks[0]
                .instruments
                .contains(&Instrument::OtherPercussion)
        );
    }
    #[test]
    fn partial_local_sticking_is_completed_from_annotation_tracks() {
        let exercise = parse_midi(&partial_sticking_fixture(), "partial.mid", None).unwrap();
        assert_eq!(
            exercise.hits.iter().map(|hit| hit.hand).collect::<Vec<_>>(),
            vec![Hand::R, Hand::L]
        );
        assert!(
            !exercise
                .warnings
                .iter()
                .any(|warning| warning.contains("no aligned R/L"))
        );
    }
    #[test]
    fn six_eight_midi_uses_three_quarter_note_beats_per_measure() {
        let exercise = parse_midi(&parallel_fixture((6, 3)), "six-eight.mid", None).unwrap();
        assert_eq!(
            (exercise.meter_numerator, exercise.meter_denominator),
            (6, 8)
        );
        assert!(exercise.hits.iter().all(|hit| hit.notation_beat < 3.0));
    }
    #[test]
    fn final_hit_inside_window_is_not_missed() {
        let e = paradiddle();
        let last = e.hits.last().unwrap().clone();
        let target = last.beat * 1000.0;
        let s = score_session(
            &[last],
            &[obs(target + 89.0, Instrument::Snare)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(s.matched, 1);
        assert_eq!(s.missed, 0);
        assert_eq!(s.results[0].judgement, Judgement::Late);
    }
    #[test]
    fn quarter_note_onsets_ignore_short_gate_duration() {
        let e = parse_midi(&quarter_fixture(), "EarDrum-reference.mid", None).unwrap();
        assert_eq!(e.hits.len(), 8);
        assert!(e.hits.iter().all(|hit| hit.raw_duration_ticks == Some(110)));
        assert!(
            e.hits
                .iter()
                .all(|hit| (hit.notation_duration_beats - 1.0).abs() < f64::EPSILON)
        );
        assert_eq!(
            e.hits
                .iter()
                .take(4)
                .map(|hit| hit.hand)
                .collect::<Vec<_>>(),
            vec![Hand::R, Hand::L, Hand::R, Hand::L]
        );
        assert_eq!(
            e.hits
                .iter()
                .take(4)
                .map(|hit| hit.beat)
                .collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0, 3.0]
        );
    }
    fn rhythm_hits(beats: &[f64]) -> Vec<ExpectedHit> {
        beats
            .iter()
            .enumerate()
            .map(|(index, beat)| ExpectedHit {
                id: format!("rhythm-{index}"),
                tick: (*beat * 480.0).round() as u64,
                beat: *beat,
                notation_beat: *beat,
                raw_duration_ticks: Some(20),
                notation_duration_beats: 0.25,
                instrument: Instrument::Snare,
                articulation: Articulation::Center,
                velocity: 100,
                accent: false,
                grace: false,
                hand: Hand::Unknown,
                channel: 9,
                note: 38,
            })
            .collect()
    }
    #[test]
    fn regular_onsets_infer_quarters_eighths_sixteenths_and_triplets() {
        let cases = [
            (vec![0.0, 1.0, 2.0, 3.0], 1.0),
            ((0..8).map(|i| i as f64 * 0.5).collect(), 0.5),
            ((0..16).map(|i| i as f64 * 0.25).collect(), 0.25),
            ((0..12).map(|i| i as f64 / 3.0).collect(), 1.0 / 3.0),
        ];
        for (beats, expected_duration) in cases {
            let mut hits = rhythm_hits(&beats);
            infer_notation(&mut hits, (4, 4));
            assert!(
                hits.iter()
                    .all(|hit| { (hit.notation_duration_beats - expected_duration).abs() < 0.001 }),
                "expected duration {expected_duration}, got {:?}",
                hits.iter()
                    .map(|hit| hit.notation_duration_beats)
                    .collect::<Vec<_>>()
            );
            assert!(
                hits.iter()
                    .zip(beats)
                    .all(|(hit, beat)| (hit.notation_beat - beat).abs() < 0.001)
            );
        }
    }
    #[test]
    fn mixed_subdivisions_and_genuine_gaps_use_onset_context() {
        let mut mixed = rhythm_hits(&[0.0, 0.5, 1.5, 2.0, 3.0, 3.5]);
        infer_notation(&mut mixed, (4, 4));
        assert_eq!(
            mixed
                .iter()
                .map(|hit| hit.notation_duration_beats)
                .collect::<Vec<_>>(),
            vec![0.5, 1.0, 0.5, 1.0, 0.5, 0.5]
        );

        let mut with_gap = rhythm_hits(&[0.0, 0.5, 1.0, 1.5, 2.0, 4.0]);
        infer_notation(&mut with_gap, (4, 4));
        assert_eq!(with_gap[4].notation_duration_beats, 0.5);
        assert!((4.0 - (with_gap[4].notation_beat + with_gap[4].notation_duration_beats)) > 1.0);
    }
    #[test]
    fn tempo_map_converts_beats_to_and_from_elapsed_time() {
        let tempo_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 120.0,
            },
            TempoChange {
                tick: 480,
                beat: 1.0,
                bpm: 60.0,
            },
        ];
        assert!((elapsed_ms_at_beat(2.0, 120.0, &tempo_map) - 1500.0).abs() < 0.001);
        assert!((beat_at_elapsed_ms(1500.0, 120.0, &tempo_map) - 2.0).abs() < 0.001);
        assert!((elapsed_ms_at_beat(2.0, 60.0, &tempo_map) - 3000.0).abs() < 0.001);
    }
    #[test]
    fn scoring_uses_tempo_map_times_without_changing_notation_beats() {
        let exercise = rhythm_hits(&[0.0, 1.0, 2.0]);
        let tempo_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 120.0,
            },
            TempoChange {
                tick: 480,
                beat: 1.0,
                bpm: 60.0,
            },
        ];
        let observed = [
            obs(0.0, Instrument::Snare),
            obs(500.0, Instrument::Snare),
            obs(1500.0, Instrument::Snare),
        ];
        let summary = score_session_with_tempo_map(
            &exercise,
            &observed,
            120.0,
            0.0,
            0.0,
            ScoringConfig::default(),
            &tempo_map,
        );
        assert_eq!(summary.matched, 3);
        assert_eq!(
            summary
                .results
                .iter()
                .map(|result| result.expected_beat.unwrap())
                .collect::<Vec<_>>(),
            vec![0.0, 1.0, 2.0]
        );
    }
    #[test]
    fn drum_map_covers_extended_gm_percussion_and_compound_meter() {
        assert_eq!(
            Instrument::classify_gm(35),
            (Instrument::Kick, Articulation::Center)
        );
        assert_eq!(
            Instrument::classify_gm(36),
            (Instrument::Kick, Articulation::Center)
        );
        assert_eq!(Instrument::from_gm(37), Instrument::Snare);
        assert_eq!(Instrument::classify_gm(37).1, Articulation::Rim);
        assert_eq!(Instrument::classify_gm(38).1, Articulation::Center);
        assert_eq!(Instrument::classify_gm(40).1, Articulation::Center);
        assert_eq!(
            Instrument::classify_gm(42),
            (Instrument::ClosedHat, Articulation::Closed)
        );
        assert_eq!(
            Instrument::classify_gm(44),
            (Instrument::ClosedHat, Articulation::Pedal)
        );
        assert_eq!(
            Instrument::classify_gm(46),
            (Instrument::OpenHat, Articulation::Open)
        );
        assert_eq!(Instrument::from_gm(39), Instrument::OtherPercussion);
        assert_eq!(Instrument::from_gm(54), Instrument::OtherPercussion);
        assert_eq!(Instrument::from_gm(80), Instrument::OtherPercussion);
        assert_eq!(Instrument::from_gm(82), Instrument::Unknown);
        // Toms must classify into three distinct identities so each can
        // engrave at its own descending staff pitch instead of collapsing
        // onto the snare line.
        for note in [50, 48] {
            assert_eq!(
                Instrument::classify_gm(note),
                (Instrument::Tom1, Articulation::Unspecified)
            );
        }
        for note in [47, 45] {
            assert_eq!(
                Instrument::classify_gm(note),
                (Instrument::Tom2, Articulation::Unspecified)
            );
        }
        for note in [43, 41] {
            assert_eq!(
                Instrument::classify_gm(note),
                (Instrument::Tom3, Articulation::Unspecified)
            );
        }
        assert_eq!(Instrument::from_gm(49), Instrument::Crash);
        assert_eq!(Instrument::from_gm(57), Instrument::Crash);
        assert_eq!(Instrument::from_gm(51), Instrument::Ride);
        assert_eq!(Instrument::from_gm(59), Instrument::Ride);
        assert_eq!(measure_beats(6, 8), 3.0);
        assert_eq!(nearest_written_value(0.75), 0.75);
        assert_eq!(nearest_written_value(1.5), 1.5);
    }
    #[test]
    fn configurable_midi_bindings_override_gm_without_changing_other_notes() {
        let bindings = vec![
            MidiBinding {
                note: 60,
                channel: 10,
                instrument: Instrument::Kick,
                articulation: Articulation::Center,
            },
            MidiBinding {
                note: 61,
                channel: 10,
                instrument: Instrument::OpenHat,
                articulation: Articulation::Open,
            },
        ];
        assert_eq!(
            classify_midi(60, 10, &bindings),
            (Instrument::Kick, Articulation::Center)
        );
        assert_eq!(
            classify_midi(61, 10, &bindings),
            (Instrument::OpenHat, Articulation::Open)
        );
        assert_eq!(
            classify_midi(42, 10, &bindings),
            (Instrument::ClosedHat, Articulation::Closed)
        );
        assert_eq!(
            classify_midi(60, 9, &bindings),
            (Instrument::OtherPercussion, Articulation::Unspecified)
        );
    }
    #[test]
    fn configurable_timing_boundaries_and_simultaneous_hits_are_deterministic() {
        let e = paradiddle();
        let mut simultaneous = vec![e.hits[0].clone(), e.hits[0].clone()];
        simultaneous[1].id = "second".into();
        let observed = vec![obs(10.0, Instrument::Snare), obs(35.0, Instrument::Snare)];
        let config = ScoringConfig {
            perfect_ms: 12.0,
            good_ms: 35.0,
            ..ScoringConfig::default()
        };
        let a = score_session_with_config(&simultaneous, &observed, 60.0, 0.0, 0.0, config);
        let b = score_session_with_config(&simultaneous, &observed, 60.0, 0.0, 0.0, config);
        assert_eq!(a, b);
        assert_eq!(a.matched, 2);
        assert!(a.results[0].excellent);
        assert!(!a.results[1].excellent);
        assert_eq!(a.results[1].judgement, Judgement::Good);
    }

    fn expected_sequence(count: usize, spacing_beats: f64) -> Vec<ExpectedHit> {
        let template = paradiddle().hits[0].clone();
        (0..count)
            .map(|index| ExpectedHit {
                id: format!("expected-{index}"),
                tick: (index as f64 * spacing_beats * 480.0).round() as u64,
                beat: index as f64 * spacing_beats,
                notation_beat: index as f64 * spacing_beats,
                ..template.clone()
            })
            .collect()
    }

    #[test]
    fn timing_boundaries_are_exact_and_have_no_gaps() {
        let config = ScoringConfig::default();
        for error in [-20.0, 0.0, 20.0] {
            assert_eq!(config.classify(error), Judgement::Perfect);
        }
        for error in [-60.0, -20.000_001, 20.000_001, 60.0] {
            assert_eq!(config.classify(error), Judgement::Good);
        }
        assert_eq!(config.classify(-60.000_001), Judgement::Early);
        assert_eq!(config.classify(-100.0), Judgement::Early);
        assert_eq!(config.classify(60.000_001), Judgement::Late);
        assert_eq!(config.classify(100.0), Judgement::Late);
        assert_eq!(config.classify(-100.000_001), Judgement::Missed);
        assert_eq!(config.classify(100.000_001), Judgement::Missed);
    }

    #[test]
    fn performance_timestamps_keep_subdivision_independent_precision_for_demo_and_midi() {
        let expected = expected_sequence(7, 1.0);
        let offsets = [0.0, 7.0, 20.0, 43.0, 80.0, -35.0, -101.0];
        let judgements = [
            Judgement::Perfect,
            Judgement::Perfect,
            Judgement::Perfect,
            Judgement::Good,
            Judgement::Late,
            Judgement::Good,
        ];
        let start_ms = 10_000.0;

        for source in [InputSource::Demo, InputSource::Midi] {
            let observed = expected
                .iter()
                .zip(offsets)
                .map(|(hit, offset)| ObservedHit {
                    timestamp_ms: start_ms + hit.beat * 1000.0 + offset,
                    instrument: hit.instrument,
                    articulation: hit.articulation,
                    velocity: 100,
                    source,
                    raw_note: (source == InputSource::Midi).then_some(38),
                    raw_channel: (source == InputSource::Midi).then_some(10),
                })
                .collect::<Vec<_>>();
            let summary = score_session(&expected, &observed, 60.0, start_ms, 0.0);

            assert_eq!(summary.matched, 6);
            assert_eq!(summary.missed, 1);
            assert_eq!(summary.extras, 1);
            for index in 0..6 {
                let result = &summary.results[index];
                assert_eq!(result.observed_ms, Some(observed[index].timestamp_ms));
                assert_eq!(
                    result.actual_timestamp_ms,
                    Some(observed[index].timestamp_ms)
                );
                assert_eq!(result.error_ms, Some(offsets[index]));
                assert_eq!(result.judgement, judgements[index]);
            }
            assert_eq!(summary.results[6].judgement, Judgement::Missed);
            let unmatched = summary.results.last().unwrap();
            assert_eq!(unmatched.judgement, Judgement::Extra);
            assert_eq!(unmatched.observed_ms, Some(observed[6].timestamp_ms));
            assert_eq!(
                unmatched.actual_timestamp_ms,
                Some(observed[6].timestamp_ms)
            );
        }
    }

    #[test]
    fn irregular_hits_and_bar_boundaries_retain_fractional_ms_at_different_tempos() {
        let template = paradiddle().hits[0].clone();
        for (bpm, beats, offsets) in [
            (60.0, [1.0, 1.137], [7.125, -35.375]),
            (120.0, [3.75, 4.25], [7.25, -35.5]),
        ] {
            let expected = beats
                .into_iter()
                .enumerate()
                .map(|(index, beat)| ExpectedHit {
                    id: format!("precision-{bpm}-{index}"),
                    beat,
                    notation_beat: beat,
                    ..template.clone()
                })
                .collect::<Vec<_>>();
            let observed = expected
                .iter()
                .zip(offsets)
                .map(|(hit, offset)| ObservedHit {
                    timestamp_ms: elapsed_ms_at_beat(hit.beat, bpm, &[]) + offset,
                    instrument: hit.instrument,
                    articulation: hit.articulation,
                    velocity: 100,
                    source: InputSource::Midi,
                    raw_note: Some(38),
                    raw_channel: Some(10),
                })
                .collect::<Vec<_>>();
            let summary = score_session(&expected, &observed, bpm, 0.0, 0.0);
            assert_eq!(summary.matched, 2);
            for index in 0..2 {
                assert_eq!(
                    summary.results[index].observed_ms,
                    Some(observed[index].timestamp_ms)
                );
                assert!(
                    (summary.results[index].error_ms.unwrap() - offsets[index]).abs() < 0.000_001
                );
            }
        }
    }

    #[test]
    fn note_scores_follow_the_documented_judgement_weights() {
        let config = ScoringConfig::default();
        for (error, expected_score) in [
            (0.0, 100.0),
            (20.0, 100.0),
            (20.000_001, 95.0),
            (60.0, 95.0),
            (60.000_001, 60.0),
            (100.0, 60.0),
            (100.000_001, 0.0),
        ] {
            assert!((config.note_score(error) - expected_score).abs() < 0.000_001);
            assert!((config.note_score(-error) - expected_score).abs() < 0.000_001);
        }
    }

    #[test]
    fn acceptance_perfect_and_single_good_scores() {
        let expected = expected_sequence(100, 0.25);
        let perfect_observed = expected
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                obs(
                    hit.beat * 1000.0 + if index % 2 == 0 { -15.0 } else { 15.0 },
                    hit.instrument,
                )
            })
            .collect::<Vec<_>>();
        let perfect = score_session(&expected, &perfect_observed, 60.0, 0.0, 0.0);
        assert_eq!(perfect.score, Some(100.0));
        assert_eq!(
            perfect
                .results
                .iter()
                .filter(|result| result.judgement == Judgement::Perfect)
                .count(),
            100
        );

        let mut mostly_perfect = perfect_observed;
        mostly_perfect[99].timestamp_ms = expected[99].beat * 1000.0 + 22.5;
        let summary = score_session(&expected, &mostly_perfect, 60.0, 0.0, 0.0);
        assert_eq!(summary.score, Some(100.0));
        assert_eq!(
            summary
                .results
                .iter()
                .filter(|result| result.judgement == Judgement::Good)
                .count(),
            1
        );
    }

    #[test]
    fn documented_example_scores_86_and_awards_two_stars() {
        let expected = expected_sequence(4, 0.5);
        let observed = expected
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                let offset = if index == 3 { -61.0 } else { 30.0 };
                obs(hit.beat * 1000.0 + offset, hit.instrument)
            })
            .collect::<Vec<_>>();
        let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.score, Some(86.3));
        assert_eq!(
            performance_rating(&summary),
            PerformanceRating {
                stars: 2,
                award: PerformanceAward::TwoStars,
            }
        );
    }

    #[test]
    fn completion_and_gold_mastery_remain_distinct() {
        let expected = expected_sequence(4, 0.5);
        let all_good = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0 + 30.0, hit.instrument))
            .collect::<Vec<_>>();
        let completed = score_session(&expected, &all_good, 60.0, 0.0, 0.0);
        assert_eq!(completed.score, Some(95.0));
        assert_eq!(
            performance_rating(&completed).award,
            PerformanceAward::Completed
        );

        let all_perfect = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
            .collect::<Vec<_>>();
        let mastered = score_session(&expected, &all_perfect, 60.0, 0.0, 0.0);
        assert_eq!(
            performance_rating(&mastered).award,
            PerformanceAward::Mastered
        );
    }

    #[test]
    fn acceptance_late_missed_and_extra_scenarios() {
        let expected = expected_sequence(100, 0.5);
        let late_observed = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0 + 61.0, hit.instrument))
            .collect::<Vec<_>>();
        let late = score_session(&expected, &late_observed, 60.0, 0.0, 0.0);
        assert_eq!(late.score, Some(60.0));
        assert_eq!(late.signed_mean_error_ms, Some(61.0));
        assert_eq!(late.timing_consistency_ms, Some(0.0));
        assert!(
            late.results
                .iter()
                .all(|result| result.judgement == Judgement::Late)
        );

        let first_ninety = expected
            .iter()
            .take(90)
            .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
            .collect::<Vec<_>>();
        let missed = score_session(&expected, &first_ninety, 60.0, 0.0, 0.0);
        assert_eq!(missed.missed, 10);
        assert_eq!(missed.score, Some(90.0));

        let mut with_extras = expected
            .iter()
            .map(|hit| obs(hit.beat * 1000.0, hit.instrument))
            .collect::<Vec<_>>();
        with_extras.extend((0..5).map(|index| obs(100_000.0 + index as f64, Instrument::Snare)));
        let extra = score_session(&expected, &with_extras, 60.0, 0.0, 0.0);
        assert_eq!(extra.extras, 5);
        assert_eq!(extra.score, Some(97.5));
    }

    #[test]
    fn optimal_matching_handles_rapid_repeats_duplicates_and_simultaneous_drums() {
        let rapid = expected_sequence(2, 0.09);
        let rapid_observed = [obs(80.0, Instrument::Snare), obs(170.0, Instrument::Snare)];
        let rapid_summary = score_session(&rapid, &rapid_observed, 60.0, 0.0, 0.0);
        assert_eq!(rapid_summary.matched, 2);
        assert_eq!(rapid_summary.missed, 0);

        let duplicate = score_session(
            &rapid[..1],
            &[obs(0.0, Instrument::Snare), obs(1.0, Instrument::Snare)],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(duplicate.matched, 1);
        assert_eq!(duplicate.extras, 1);
        assert_eq!(duplicate.score, Some(50.0));

        let mut simultaneous = vec![rapid[0].clone(), rapid[0].clone()];
        simultaneous[1].id = "kick".into();
        simultaneous[1].instrument = Instrument::Kick;
        simultaneous[1].note = 36;
        simultaneous.push(ExpectedHit {
            id: "closed-hat".into(),
            instrument: Instrument::ClosedHat,
            articulation: Articulation::Closed,
            note: 42,
            ..rapid[0].clone()
        });
        let simultaneous_summary = score_session(
            &simultaneous,
            &[
                obs(5.0, Instrument::Kick),
                obs(-5.0, Instrument::Snare),
                obs(3.0, Instrument::ClosedHat),
            ],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(simultaneous_summary.matched, 3);
        assert_eq!(simultaneous_summary.score, Some(100.0));
    }

    #[test]
    fn offsets_statistics_empty_sessions_and_rounding_are_accurate() {
        let expected = expected_sequence(2, 1.0);
        let calibrated = score_session(
            &expected[..1],
            &[obs(50.0, Instrument::Snare)],
            60.0,
            0.0,
            50.0,
        );
        assert_eq!(calibrated.results[0].error_ms, Some(0.0));
        assert_eq!(calibrated.score, Some(100.0));

        let statistics = score_session(
            &expected,
            &[
                obs(-10.0, Instrument::Snare),
                obs(1020.0, Instrument::Snare),
            ],
            60.0,
            0.0,
            0.0,
        );
        assert_eq!(statistics.signed_mean_error_ms, Some(5.0));
        assert_eq!(statistics.mean_abs_error_ms, Some(15.0));
        assert_eq!(statistics.timing_consistency_ms, Some(15.0));

        let empty = score_session(&[], &[obs(0.0, Instrument::Snare)], 60.0, 0.0, 0.0);
        assert_eq!(empty.score, None);
        assert_eq!(empty.extras, 1);
        assert_eq!(empty.timing_consistency_ms, None);

        let hundred = expected_sequence(100, 0.5);
        let almost_perfect = hundred
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                obs(
                    hit.beat * 1000.0 + if index == 0 { 20.000_001 } else { 0.0 },
                    hit.instrument,
                )
            })
            .collect::<Vec<_>>();
        let rounded = score_session(&hundred, &almost_perfect, 60.0, 0.0, 0.0);
        assert_eq!(rounded.score, Some(100.0));
        assert_ne!(rounded.results[0].judgement, Judgement::Perfect);
    }
    fn fixture(ambiguous: bool) -> Vec<u8> {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u24, u28},
        };
        let mut t = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(500_000))),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Lyric(b"R")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            },
        ];
        if ambiguous {
            t.push(TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            });
        } else {
            t.extend([
                TrackEvent {
                    delta: u28::new(480),
                    kind: TrackEventKind::Meta(MetaMessage::Lyric(b"L")),
                },
                TrackEvent {
                    delta: u28::new(0),
                    kind: TrackEventKind::Midi {
                        channel: u4::new(9),
                        message: MidiMessage::NoteOn {
                            key: u7::new(38),
                            vel: u7::new(100),
                        },
                    },
                },
                TrackEvent {
                    delta: u28::new(0),
                    kind: TrackEventKind::Midi {
                        channel: u4::new(9),
                        message: MidiMessage::NoteOn {
                            key: u7::new(38),
                            vel: u7::new(0),
                        },
                    },
                },
            ]);
        }
        t.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header {
                format: Format::SingleTrack,
                timing: Timing::Metrical(u15::new(480)),
            },
            tracks: vec![t],
        };
        let mut out = vec![];
        smf.write_std(&mut out).unwrap();
        out
    }
    fn kit_fixture(notes: &[(u32, u8)]) -> Vec<u8> {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u28},
        };
        let mut track = notes
            .iter()
            .map(|(delta, note)| TrackEvent {
                delta: u28::new(*delta),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(*note),
                        vel: u7::new(100),
                    },
                },
            })
            .collect::<Vec<_>>();
        track.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header {
                format: Format::SingleTrack,
                timing: Timing::Metrical(u15::new(480)),
            },
            tracks: vec![track],
        };
        let mut out = vec![];
        smf.write_std(&mut out).unwrap();
        out
    }
    fn parallel_fixture(meter: (u8, u8)) -> Vec<u8> {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u24, u28},
        };
        let conductor = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TrackName(b"Conductor")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(600_000))),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TimeSignature(meter.0, meter.1, 24, 8)),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Text(b"R")),
            },
            TrackEvent {
                delta: u28::new(240),
                kind: TrackEventKind::Meta(MetaMessage::Marker(b"L")),
            },
            TrackEvent {
                delta: u28::new(240),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(400_000))),
            },
            TrackEvent {
                delta: u28::new(240),
                kind: TrackEventKind::Meta(MetaMessage::CuePoint(b"R")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let drums = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TrackName(b"Drums")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(36),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(240),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(480),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(44),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let other = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TrackName(b"Other")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(0),
                    message: MidiMessage::NoteOn {
                        key: u7::new(60),
                        vel: u7::new(90),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let smf = Smf {
            header: Header {
                format: Format::Parallel,
                timing: Timing::Metrical(u15::new(480)),
            },
            tracks: vec![conductor, drums, other],
        };
        let mut out = vec![];
        smf.write_std(&mut out).unwrap();
        out
    }
    fn mixed_format_zero_fixture() -> Vec<u8> {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u28},
        };
        let track = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(0),
                    message: MidiMessage::NoteOn {
                        key: u7::new(60),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(480),
                kind: TrackEventKind::Midi {
                    channel: u4::new(0),
                    message: MidiMessage::NoteOn {
                        key: u7::new(64),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(36),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let smf = Smf {
            header: Header {
                format: Format::SingleTrack,
                timing: Timing::Metrical(u15::new(480)),
            },
            tracks: vec![track],
        };
        let mut out = vec![];
        smf.write_std(&mut out).unwrap();
        out
    }
    fn partial_sticking_fixture() -> Vec<u8> {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u28},
        };
        let annotations = vec![
            TrackEvent {
                delta: u28::new(480),
                kind: TrackEventKind::Meta(MetaMessage::Lyric(b"L")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let drums = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Lyric(b"R")),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(480),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
            },
        ];
        let smf = Smf {
            header: Header {
                format: Format::Parallel,
                timing: Timing::Metrical(u15::new(480)),
            },
            tracks: vec![annotations, drums],
        };
        let mut out = vec![];
        smf.write_std(&mut out).unwrap();
        out
    }
    fn quarter_fixture() -> Vec<u8> {
        use midly::{
            Format, Header, Smf, TrackEvent, TrackEventKind,
            num::{u4, u7, u15, u24, u28},
        };
        let mut track = vec![
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::Tempo(u24::new(750_000))),
            },
            TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)),
            },
        ];
        for index in 0..8 {
            let lead = if index == 0 { 0 } else { 370 };
            let hand = if index % 2 == 0 {
                b"R".as_slice()
            } else {
                b"L".as_slice()
            };
            track.push(TrackEvent {
                delta: u28::new(lead),
                kind: TrackEventKind::Meta(MetaMessage::Lyric(hand)),
            });
            track.push(TrackEvent {
                delta: u28::new(0),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOn {
                        key: u7::new(38),
                        vel: u7::new(100),
                    },
                },
            });
            track.push(TrackEvent {
                delta: u28::new(110),
                kind: TrackEventKind::Midi {
                    channel: u4::new(9),
                    message: MidiMessage::NoteOff {
                        key: u7::new(38),
                        vel: u7::new(0),
                    },
                },
            });
        }
        track.push(TrackEvent {
            delta: u28::new(0),
            kind: TrackEventKind::Meta(MetaMessage::EndOfTrack),
        });
        let smf = Smf {
            header: Header {
                format: Format::SingleTrack,
                timing: Timing::Metrical(u15::new(480)),
            },
            tracks: vec![track],
        };
        let mut out = vec![];
        smf.write_std(&mut out).unwrap();
        out
    }

    fn dense_expected(count: usize, spacing_ms: f64) -> Vec<ExpectedHit> {
        let template = paradiddle().hits[0].clone();
        (0..count)
            .map(|index| ExpectedHit {
                id: format!("dense-{index}"),
                beat: index as f64 * spacing_ms / 1000.0,
                notation_beat: index as f64 * spacing_ms / 1000.0,
                tick: index as u64,
                ..template.clone()
            })
            .collect()
    }

    #[derive(Clone, Default)]
    struct ReferencePlan {
        utility: i32,
        matches: usize,
        exact: usize,
        error_ns: i64,
        pairs: Vec<(usize, usize)>,
    }

    fn reference_preferred(candidate: &ReferencePlan, current: &ReferencePlan) -> bool {
        candidate.utility > current.utility
            || (candidate.utility == current.utility
                && (candidate.matches > current.matches
                    || (candidate.matches == current.matches
                        && (candidate.exact > current.exact
                            || (candidate.exact == current.exact
                                && (candidate.error_ns < current.error_ns
                                    || (candidate.error_ns == current.error_ns
                                        && candidate.pairs < current.pairs)))))))
    }

    fn reference_local_plan(
        expected: &[ExpectedHit],
        targets: &[f64],
        observed: &[ObservedHit],
        expected_indices: &[usize],
        observed_indices: &[usize],
        config: ScoringConfig,
    ) -> ReferencePlan {
        #[allow(clippy::too_many_arguments)]
        fn visit(
            expected: &[ExpectedHit],
            targets: &[f64],
            observed: &[ObservedHit],
            expected_indices: &[usize],
            observed_indices: &[usize],
            config: ScoringConfig,
            expected_cursor: usize,
            observed_cursor: usize,
            plan: &mut ReferencePlan,
            best: &mut ReferencePlan,
        ) {
            if expected_cursor == expected_indices.len() {
                if reference_preferred(plan, best) {
                    *best = plan.clone();
                }
                return;
            }
            visit(
                expected,
                targets,
                observed,
                expected_indices,
                observed_indices,
                config,
                expected_cursor + 1,
                observed_cursor,
                plan,
                best,
            );
            let expected_index = expected_indices[expected_cursor];
            for candidate in observed_cursor..observed_indices.len() {
                let observed_index = observed_indices[candidate];
                let error = observed[observed_index].timestamp_ms - targets[expected_index];
                if error.abs() > config.boundaries().2 {
                    continue;
                }
                let utility = config.note_score(error).round() as i32
                    + SCORING_INVALID_HIT_PENALTY.round() as i32;
                let exact = usize::from(
                    observed[observed_index].raw_note == Some(expected[expected_index].note),
                );
                plan.utility += utility;
                plan.matches += 1;
                plan.exact += exact;
                plan.error_ns += (error.abs() * 1_000_000.0).round() as i64;
                plan.pairs.push((expected_index, observed_index));
                visit(
                    expected,
                    targets,
                    observed,
                    expected_indices,
                    observed_indices,
                    config,
                    expected_cursor + 1,
                    candidate + 1,
                    plan,
                    best,
                );
                plan.pairs.pop();
                plan.error_ns -= (error.abs() * 1_000_000.0).round() as i64;
                plan.exact -= exact;
                plan.matches -= 1;
                plan.utility -= utility;
            }
        }
        let mut best = ReferencePlan::default();
        visit(
            expected,
            targets,
            observed,
            expected_indices,
            observed_indices,
            config,
            0,
            0,
            &mut ReferencePlan::default(),
            &mut best,
        );
        best
    }

    fn reference_v4_assignments(
        expected: &[ExpectedHit],
        observed: &[ObservedHit],
        config: ScoringConfig,
    ) -> Vec<Option<usize>> {
        let targets = expected
            .iter()
            .map(|hit| elapsed_ms_at_beat(hit.beat, 60.0, &[]))
            .collect::<Vec<_>>();
        let mut expected_order = (0..expected.len()).collect::<Vec<_>>();
        expected_order.sort_by(|left, right| {
            targets[*left]
                .total_cmp(&targets[*right])
                .then(left.cmp(right))
        });
        let mut confirmed = vec![false; expected.len()];
        let mut consumed = vec![false; observed.len()];
        let mut assignments = vec![None; expected.len()];
        for current in expected_order {
            let watermark = targets[current] + 2.0 * config.boundaries().2 + 0.001;
            let instrument = expected[current].instrument;
            let mut observed_indices = observed
                .iter()
                .enumerate()
                .filter(|(index, hit)| {
                    !consumed[*index]
                        && hit.instrument == instrument
                        && hit.timestamp_ms <= watermark
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            observed_indices.sort_by(|left, right| {
                observed[*left]
                    .timestamp_ms
                    .total_cmp(&observed[*right].timestamp_ms)
                    .then(left.cmp(right))
            });
            let mut expected_indices = expected
                .iter()
                .enumerate()
                .filter(|(index, hit)| !confirmed[*index] && hit.instrument == instrument)
                .filter(|(index, _)| {
                    targets[*index] <= targets[current] + 2.0 * config.boundaries().2 + 0.000_001
                })
                .filter(|(index, _)| {
                    observed_indices.iter().any(|observed_index| {
                        (observed[*observed_index].timestamp_ms - targets[*index]).abs()
                            <= config.boundaries().2
                    })
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            if !expected_indices.contains(&current) {
                expected_indices.push(current);
            }
            expected_indices.sort_by(|left, right| {
                targets[*left]
                    .total_cmp(&targets[*right])
                    .then(left.cmp(right))
            });
            let plan = reference_local_plan(
                expected,
                &targets,
                observed,
                &expected_indices,
                &observed_indices,
                config,
            );
            if let Some(observed_index) =
                plan.pairs
                    .iter()
                    .find_map(|(expected_index, observed_index)| {
                        (*expected_index == current).then_some(*observed_index)
                    })
            {
                assignments[current] = Some(observed_index);
                consumed[observed_index] = true;
            }
            confirmed[current] = true;
        }
        assignments
    }

    #[test]
    fn v4_incremental_engine_matches_independent_short_sequence_reference() {
        let expected = dense_expected(3, 62.5);
        let candidates = [-100.0, -50.0, 0.0, 50.0, 100.0, 150.0, 200.0, 250.0];
        for first in 0..candidates.len() {
            for second in first..candidates.len() {
                for third in second..candidates.len() {
                    let observed = [first, second, third]
                        .map(|index| obs(candidates[index], Instrument::Snare));
                    let reference =
                        reference_v4_assignments(&expected, &observed, ScoringConfig::default())
                            .into_iter()
                            .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                            .collect::<Vec<_>>();
                    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
                    let actual = summary.results[..expected.len()]
                        .iter()
                        .map(|result| result.observed_ms)
                        .collect::<Vec<_>>();
                    assert_eq!(actual, reference, "case {first}/{second}/{third}");
                }
            }
        }
    }

    #[test]
    fn v4_engine_matches_independent_reference_across_spacings_and_configured_windows() {
        let configs = [
            ScoringConfig::default(),
            ScoringConfig {
                perfect_ms: 10.0,
                good_ms: 30.0,
                ..ScoringConfig::default()
            },
            ScoringConfig {
                perfect_ms: 40.0,
                good_ms: 60.0,
                ..ScoringConfig::default()
            },
        ];
        let candidates = [
            -120.0, -60.0, -20.0, 0.0, 20.0, 60.0, 120.0, 180.0, 240.0, 300.0, 420.0, 480.0,
        ];
        for spacing in [50.0, 100.0, 200.0] {
            let expected = dense_expected(3, spacing);
            for config in configs {
                for first in 0..candidates.len() {
                    for second in first..candidates.len() {
                        for third in second..candidates.len() {
                            let observed = [first, second, third]
                                .map(|index| obs(candidates[index], Instrument::Snare));
                            let reference = reference_v4_assignments(&expected, &observed, config)
                                .into_iter()
                                .map(|assignment| {
                                    assignment.map(|index| observed[index].timestamp_ms)
                                })
                                .collect::<Vec<_>>();
                            let summary = score_session_with_config(
                                &expected, &observed, 60.0, 0.0, 0.0, config,
                            );
                            let actual = summary.results[..expected.len()]
                                .iter()
                                .map(|result| result.observed_ms)
                                .collect::<Vec<_>>();
                            assert_eq!(
                                actual, reference,
                                "spacing {spacing} config {config:?} case {first}/{second}/{third}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn v4_grace_cluster_matches_independent_reference() {
        // A flam: the grace stroke is an ordinary scored candidate slightly
        // before its principal, so its overlapping window is resolved by the
        // same ordered score-first reference, with no grace-specific window.
        let mut expected = dense_expected(2, 30.0);
        expected[0].grace = true;
        expected[1].beat = 0.03;
        let mut later = dense_expected(1, 130.0).remove(0);
        later.beat = 0.13;
        later.id = "grace-principal-later".into();
        expected.push(later);
        let candidates = [-20.0, 0.0, 10.0, 30.0, 40.0, 60.0, 100.0, 130.0, 160.0];
        for first in 0..candidates.len() {
            for second in first..candidates.len() {
                for third in second..candidates.len() {
                    let observed = [first, second, third]
                        .map(|index| obs(candidates[index], Instrument::Snare));
                    let reference =
                        reference_v4_assignments(&expected, &observed, ScoringConfig::default())
                            .into_iter()
                            .map(|assignment| assignment.map(|index| observed[index].timestamp_ms))
                            .collect::<Vec<_>>();
                    let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
                    let actual = summary.results[..expected.len()]
                        .iter()
                        .map(|result| result.observed_ms)
                        .collect::<Vec<_>>();
                    assert_eq!(actual, reference, "grace case {first}/{second}/{third}");
                }
            }
        }
    }

    #[test]
    fn v4_score_first_locality_prefers_nine_perfect_hits_over_a_shifted_chain() {
        let expected = dense_expected(10, 62.5);
        let mut observed = expected
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 3)
            .map(|(_, hit)| obs(hit.beat * 1000.0 + 5.0, Instrument::Snare))
            .collect::<Vec<_>>();
        observed.push(obs(
            expected.last().unwrap().beat * 1000.0 + 70.0,
            Instrument::Snare,
        ));
        let summary = score_session(&expected, &observed, 60.0, 0.0, 0.0);
        assert_eq!(summary.score, Some(85.0));
        assert_eq!(summary.matched, 9);
        assert_eq!(summary.missed, 1);
        assert_eq!(summary.extras, 1);
        assert_eq!(summary.results[3].judgement, Judgement::Missed);
        assert!(
            summary.results[4..10]
                .iter()
                .all(|result| result.judgement == Judgement::Perfect)
        );
    }

    #[test]
    fn v4_miss_confirms_only_after_the_inclusive_late_boundary() {
        let expected = dense_expected(1, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 1_000.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(1_200.0).unwrap();
        assert!(scorer.feedback().unwrap().is_empty());
        scorer.advance_event_time(1_200.001).unwrap();
        let feedback = scorer.feedback().unwrap();
        assert_eq!(feedback.len(), 1);
        assert!(feedback[0].confirmed);
        assert_eq!(feedback[0].result.judgement, Judgement::Missed);
    }

    #[test]
    fn v4_confirmed_miss_cannot_be_reopened_by_late_delivery() {
        let expected = dense_expected(1, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(200.001).unwrap();
        let error = scorer
            .observe(obs(100.0, Instrument::Snare), 100.0)
            .unwrap_err();
        assert!(matches!(
            error,
            IncrementalScoringError::LateDelivery { .. }
        ));
        assert_eq!(scorer.summary().missed, 1);
    }

    #[test]
    fn v4_delivery_contract_matrix_matches_the_documented_grace_and_calibration_bound() {
        // Issue 382 (T2 matrix, from #347 F2/§11): receipt delay is the gap
        // between an event's own time and the frame watermark at delivery.
        // main.rs advances that watermark at
        // `audible now - max(calibration, 0) - SCORING_DELIVERY_GRACE_MS`,
        // while an event reaches the scorer at `event time - calibration`.
        // The scorer itself only enforces `event >= watermark`, so this test
        // pins the resulting tolerated delay, `32 + max(C, 0) - C`, and the
        // integrity outcome on both sides of it for every calibration sign.
        const GRACE_MS: f64 = 32.0;
        const TARGET_MS: f64 = 1_000.0;
        for calibration in [-60.0_f64, 0.0, 45.0] {
            let tolerated = GRACE_MS + calibration.max(0.0) - calibration;
            for delay in [
                0.0,
                8.0,
                16.0,
                32.0,
                33.0,
                64.0,
                tolerated,
                tolerated + 1.0,
                150.0,
            ] {
                let expected = dense_expected(1, 1_000.0);
                let mut scorer = IncrementalScorer::new(
                    &expected,
                    60.0,
                    TARGET_MS,
                    ScoringConfig::default(),
                    &[],
                );
                let event_ms = TARGET_MS - calibration;
                let watermark = TARGET_MS + delay - calibration.max(0.0) - GRACE_MS;
                scorer.advance_event_time(watermark).unwrap();
                let result = scorer.observe(obs(event_ms, Instrument::Snare), event_ms);
                let accepted = delay <= tolerated + 0.000_001;
                assert_eq!(
                    result.is_ok(),
                    accepted,
                    "calibration {calibration} ms, receipt delay {delay} ms (tolerated {tolerated} ms)"
                );
                if !accepted {
                    assert!(matches!(
                        result,
                        Err(IncrementalScoringError::LateDelivery { .. })
                    ));
                }
                // A delayed delivery never replaces a settled decision with a
                // second one: the note is either matched exactly once or
                // remains a single miss.
                let summary = scorer.finish().unwrap();
                assert_eq!(summary.matched, usize::from(accepted));
                assert_eq!(summary.missed, 1 - usize::from(accepted));
                assert_eq!(summary.extras, 0);
            }
        }
    }

    #[test]
    fn v4_retained_ledger_attributes_a_boundary_hit_after_the_handoff() {
        // Issue 158: one 4/4 bar of 16 snare sixteenths at 60 BPM. A seamless
        // handoff fires 260 ms before the boundary - before the final note's
        // target - so the previous attempt's ledger must still attribute that
        // correctly timed hit after the handoff, and the handoff must not act
        // on results that are not complete yet.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        // Handoff watermark: 260 ms before the boundary.
        scorer.advance_event_time(3_740.0).unwrap();
        assert_eq!(scorer.unsettled_expected(), 1);
        // The final hit arrives 0.9 ms after its target, after the handoff:
        // the retained ledger owns it by its covering matching window.
        assert!(scorer.can_attribute(3_750.9, Instrument::Snare));
        scorer
            .observe(obs(3_750.9, Instrument::Snare), 3_750.9)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.score, Some(100.0));
        // Once every expected note is settled, the retained ledger owns
        // nothing more: later hits route to the successor ledger.
        assert_eq!(scorer.unsettled_expected(), 0);
        assert!(!scorer.can_attribute(3_950.0, Instrument::Snare));
    }

    #[test]
    fn v4_retained_ledger_rejects_late_delivery_behind_its_watermark() {
        // Issue 158 review: a boundary hit that arrives within the matching
        // window but behind the settled watermark is a late delivery and must
        // route to the successor ledger instead of reopening a settled
        // decision.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        // Exactly at the watermark: still attributable (the inclusive
        // watermark boundary guards only deliveries strictly behind it).
        assert!(scorer.can_attribute(3_740.0, Instrument::Snare));
        // Once the watermark moves past the final target, a hit at that
        // target is a late delivery: no longer attributable, and it must not
        // reopen or double-count the still-unconfirmed note.
        scorer.advance_event_time(3_751.0).unwrap();
        assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
        assert!(matches!(
            scorer.observe(obs(3_750.9, Instrument::Snare), 3_750.9),
            Err(IncrementalScoringError::LateDelivery { .. })
        ));
        // The unconfirmed note stays a single decision: missed at finish.
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 15);
        assert_eq!(summary.missed, 1);
    }

    #[test]
    fn v4_retained_ledger_accepts_a_valid_late_boundary_hit() {
        // Issue 158 review: valid late delivery across the retained ledger.
        // The final hit arrives 40 ms after its target - within the matching
        // window, before the miss frontier - and must still be counted.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        assert!(scorer.can_attribute(3_790.0, Instrument::Snare));
        scorer
            .observe(obs(3_790.0, Instrument::Snare), 3_790.0)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[15].judgement, Judgement::Good);
    }

    #[test]
    fn v4_retained_ledger_routes_boundary_hits_by_instrument_identity() {
        // Issue 158 review: attribution matches by expected identity, so a
        // foreign instrument at the boundary is not consumed by the retained
        // ledger even inside the window, while the expected instrument is.
        let mut expected = dense_expected(16, 250.0);
        expected[15].instrument = Instrument::Kick;
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        // A snare strike at the final kick's target cannot match it and is
        // left for the successor ledger to classify as an extra.
        assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
        // The expected kick inside the same window is attributable.
        assert!(scorer.can_attribute(3_750.9, Instrument::Kick));
        scorer
            .observe(obs(3_750.9, Instrument::Kick), 3_750.9)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
    }

    #[test]
    fn v4_retained_ledger_routes_latency_calibrated_boundary_hits() {
        // Issue 158 review: input latency calibration shifts every hit's
        // authoritative event time backwards, so the retained ledger's
        // matching window must be probed with the calibrated time - exactly
        // as the web hit turn does - and not with the raw arrival timestamp.
        // A boundary hit that arrives well after the handoff (and after the
        // target plus the full matching window in raw time) is still a
        // perfect on-time hit once calibrated, and it must be routed to the
        // retained ledger, counted exactly once, and never misattributed by
        // its raw time.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        let latency_ms = 100.0;
        // The raw Web MIDI timestamp is late by the latency shift; the
        // calibrated event time is the hit's true time 0.9 ms after its
        // target.
        let raw_ms = 3_750.9 + latency_ms;
        let calibrated_ms = raw_ms - latency_ms;
        // Routing by the raw timestamp would miss the window entirely and
        // hand the hit to the successor ledger, where it is an unusable
        // early extra: the calibrated time is the only authoritative probe.
        assert!(!scorer.can_attribute(raw_ms, Instrument::Snare));
        assert!(scorer.can_attribute(calibrated_ms, Instrument::Snare));
        scorer
            .observe(obs(calibrated_ms, Instrument::Snare), calibrated_ms)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[15].judgement, Judgement::Perfect);
        assert!(
            (summary.results[15].error_ms.unwrap() - 0.9).abs() < 1e-6,
            "calibrated error, not the raw arrival shift"
        );
    }

    #[test]
    fn v4_retained_ledger_survives_a_tempo_change_retime_across_the_boundary() {
        // Issue 158 review: a tempo change while the previous attempt's
        // ledger is still draining retimes the unconfirmed notes' targets on
        // the new tempo. The retained ledger's boundary ownership must
        // follow the retimed target: the final hit at its new tempo's true
        // time stays attributable to the old ledger, is observed there
        // against the retimed target, and still yields a complete clean
        // summary.
        let expected = dense_expected(16, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in expected.iter().take(15) {
            scorer
                .observe(obs(hit.beat * 1000.0, Instrument::Snare), hit.beat * 1000.0)
                .unwrap();
        }
        scorer.advance_event_time(3_740.0).unwrap();
        // The tempo halves across the boundary: the unconfirmed final note's
        // target moves from 3 750 ms to 7 500 ms, past the settled
        // watermark.
        let retimed_map = [TempoChange {
            tick: 0,
            beat: 0.0,
            bpm: 30.0,
        }];
        // The web tempo change passes the new tempo together with a tempo
        // map starting at that tempo, so the effective event tempo halves.
        scorer.retime(30.0, &retimed_map);
        assert_eq!(scorer.unsettled_expected(), 1);
        // The retimed ledger still owns the boundary hit at the new target,
        // and it rejects nothing: the hit inside the retimed window is a
        // perfect on-time hit of the retained attempt.
        assert!(scorer.can_attribute(7_500.9, Instrument::Snare));
        assert!(!scorer.can_attribute(3_750.9, Instrument::Snare));
        scorer
            .observe(obs(7_500.9, Instrument::Snare), 7_500.9)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.matched, 16);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
        assert_eq!(summary.results[15].judgement, Judgement::Perfect);
    }

    #[test]
    fn v4_retime_settles_every_unconfirmed_note_even_when_targets_reorder() {
        // A retime can move unconfirmed targets before already-confirmed ones.
        // The next-note cursor must follow the first unconfirmed note in the
        // retimed order, not a binary partition that assumes confirmed notes
        // form a prefix (they no longer do). Otherwise an unconfirmed note
        // between two confirmed ones is never finalized.
        let mut expected = dense_expected(7, 1_000.0);
        let mut last = dense_expected(1, 1_000.0).remove(0);
        last.beat = 20.0;
        last.id = "retime-last".into();
        expected.push(last);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.advance_event_time(5_200.001).unwrap();
        assert_eq!(scorer.unsettled_expected(), 2);
        let retimed_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 720.0,
            },
            TempoChange {
                tick: 3_120,
                beat: 6.5,
                bpm: 30.0,
            },
        ];
        scorer.retime(720.0, &retimed_map);
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.expected, expected.len());
        assert_eq!(summary.results.len(), expected.len());
        assert_eq!(scorer.unsettled_expected(), 0);
    }

    #[test]
    fn v4_rebase_origin_keeps_retimed_targets_aligned_with_a_negative_origin() {
        // Pause/resume rebases the scoring origin. The origin can be negative
        // (practice started at a later bar than the performance clock) and the
        // exercise can change tempo, so the unconfirmed notes must follow the
        // new origin through the tempo map - a shifted target either side of a
        // tempo change would otherwise turn a correct hit into a miss.
        let expected = dense_expected(2, 4_000.0);
        let tempo_map = [
            TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: 60.0,
            },
            TempoChange {
                tick: 960,
                beat: 2.0,
                bpm: 120.0,
            },
        ];
        let mut scorer = IncrementalScorer::new(
            &expected,
            60.0,
            -5_000.0,
            ScoringConfig::default(),
            &tempo_map,
        );
        let first_target = -5_000.0 + elapsed_ms_at_beat(expected[0].beat, 60.0, &tempo_map);
        scorer
            .observe(obs(first_target, Instrument::Snare), first_target)
            .unwrap();
        scorer
            .advance_event_time(first_target + 2.0 * DEFAULT_MATCH_MS + 1.0)
            .unwrap();
        assert_eq!(scorer.unsettled_expected(), 1);

        let next_origin = -5_500.0;
        scorer.rebase_origin(next_origin);
        assert_eq!(scorer.origin_ms(), next_origin);

        let second_target = next_origin + elapsed_ms_at_beat(expected[1].beat, 60.0, &tempo_map);
        scorer
            .observe(obs(second_target, Instrument::Snare), second_target)
            .unwrap();
        let summary = scorer.finish().unwrap();
        assert_eq!(summary.expected, 2);
        assert_eq!(summary.matched, 2);
        assert_eq!(summary.missed, 0);
        assert_eq!(summary.extras, 0);
    }

    #[test]
    fn v4_per_hit_work_does_not_grow_with_the_expected_set() {
        // Issue #348 F1: the scorer used to scan every expected and observed
        // note per hit. The count is deterministic work, not wall time.
        let feed = |expected_count: usize| {
            let expected = dense_expected(expected_count, 125.0);
            let mut scorer =
                IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
            EXPECTED_SCAN_STEPS.with(|steps| steps.set(0));
            for index in 0..500 {
                let at = index as f64 * 125.0;
                scorer.advance_event_time(at).unwrap();
                scorer.observe(obs(at, Instrument::Snare), at).unwrap();
                scorer.take_feedback_update().unwrap();
            }
            EXPECTED_SCAN_STEPS.with(std::cell::Cell::get)
        };
        let small = feed(500);
        let large = feed(50_000);
        assert!(
            large <= small + 10_000,
            "expected-note scan work grew with the expected set: {small} -> {large}"
        );
    }

    #[test]
    fn v4_settled_observed_hits_are_compacted() {
        // Issue #348 F1: consumed and confirmed-invalid hits are dropped once
        // they outnumber the live ones, so per-tick scans stay proportional to
        // the live window rather than the whole session.
        let expected = dense_expected(4, 250.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for index in 0..200 {
            let at = index as f64 * 10.0;
            scorer.advance_event_time(at).unwrap();
            scorer.observe(obs(at, Instrument::Kick), at).unwrap();
            scorer.take_feedback_update().unwrap();
        }
        scorer.advance_event_time(10_000.0).unwrap();
        assert!(
            scorer.observed.len() < 16,
            "observed retained {} entries",
            scorer.observed.len()
        );
    }

    #[test]
    fn v4_projects_unmatched_hits_before_confirming_them() {
        let mut future = dense_expected(1, 100.0);
        future[0].beat = 1.0;
        let mut scorer = IncrementalScorer::new(&future, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer
            .observe(obs(150.0, Instrument::Snare), 150.0)
            .unwrap();
        let feedback = scorer.feedback().unwrap();
        assert_eq!(feedback.len(), 1);
        assert!(!feedback[0].confirmed);
        assert_eq!(feedback[0].result.judgement, Judgement::Extra);

        let expected = dense_expected(1, 100.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        scorer.observe(obs(0.0, Instrument::Kick), 0.0).unwrap();
        let feedback = scorer.feedback().unwrap();
        assert_eq!(feedback.len(), 1);
        assert!(!feedback[0].confirmed);
        assert_eq!(feedback[0].result.judgement, Judgement::WrongInstrument);
    }

    #[test]
    fn v4_batching_does_not_change_admissible_results() {
        let expected = dense_expected(8, 62.5);
        let observed = expected
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != 2)
            .map(|(_, hit)| obs(hit.beat * 1000.0 + 8.0, Instrument::Snare))
            .collect::<Vec<_>>();
        let mut batched =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in &observed {
            batched.observe(hit.clone(), hit.timestamp_ms).unwrap();
        }
        let batched = batched.finish().unwrap();

        let mut streamed =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for hit in &observed {
            streamed.observe(hit.clone(), hit.timestamp_ms).unwrap();
            streamed
                .advance_event_time((hit.timestamp_ms - 1.0).max(0.0))
                .unwrap();
        }
        let streamed = streamed.finish().unwrap();
        assert_eq!(streamed, batched);
    }

    #[test]
    fn v4_pathological_simultaneous_cluster_fails_explicitly() {
        let expected = dense_expected(129, 0.0);
        let mut scorer =
            IncrementalScorer::new(&expected, 60.0, 0.0, ScoringConfig::default(), &[]);
        for index in 0..129 {
            let mut hit = obs(0.0, Instrument::Snare);
            hit.raw_note = Some((index % 128) as u8);
            scorer.observe(hit, 0.0).unwrap();
        }
        assert!(matches!(
            scorer.feedback(),
            Err(IncrementalScoringError::Overloaded {
                expected: 129,
                observed: 129
            })
        ));
        assert!(scorer.is_overloaded());
    }
}
