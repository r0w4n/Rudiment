//! Pure musical domain model for Rudiment. This crate deliberately has no web/UI dependencies.

use midly::{Format, MetaMessage, MidiMessage, Smf, Timing, TrackEventKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use thiserror::Error;

pub mod adaptive;
pub mod dynamics;
pub mod precision;
pub mod scoring;

pub use scoring::{
    DEFAULT_GOOD_MS, DEFAULT_MATCH_MS, DEFAULT_PERFECT_MS, HitResult, IncrementalScorer,
    IncrementalScoringError, Judgement, PerformanceAward, PerformanceRating,
    SCORING_INVALID_HIT_PENALTY, SCORING_LOCAL_WORK_LIMIT, SCORING_VERSION, ScoringConfig,
    ScoringFeedback, SessionSummary, matching_window_ms, matching_window_ms_with_tempo_map,
    performance_rating, score_session, score_session_v3_with_tempo_map, score_session_with_config,
    score_session_with_tempo_map, summary_from_results,
};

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

#[cfg(test)]
mod tests {
    use super::*;
    pub(crate) fn obs(ms: f64, instrument: Instrument) -> ObservedHit {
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
}
