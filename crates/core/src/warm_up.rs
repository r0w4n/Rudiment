//! Assemble familiar, complete bars into one ordinary MIDI exercise.

use midly::{
    Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
    num::{u4, u7, u15, u24, u28},
};
use thiserror::Error;

use crate::{Exercise, Hand};

const PPQ: u32 = 480;
const BEATS_PER_BAR: u32 = 4;
const BARS_PER_SOURCE: u32 = 2;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum WarmUpError {
    #[error("A warm-up needs at least one playable source")]
    Empty,
    #[error("Warm-up sources must have playable 4/4 percussion in PPQ timing")]
    IncompatibleSource,
    #[error("Warm-up tempo must be between 30 and 210 BPM")]
    InvalidTempo,
    #[error("The warm-up MIDI could not be written: {0}")]
    Write(String),
}

/// Each source contributes its first one or two complete bars. The caller
/// supplies the easy-to-hard-to-easy order. This deliberately retains source
/// pitches, channels, velocities, sticking and note gates; the fixed tempo and
/// bar boundaries make transitions predictable for the existing transport.
pub fn assemble(sources: &[Exercise], bpm: u32) -> Result<Vec<u8>, WarmUpError> {
    if sources.is_empty() {
        return Err(WarmUpError::Empty);
    }
    if !(30..=210).contains(&bpm) {
        return Err(WarmUpError::InvalidTempo);
    }
    if sources.iter().any(|source| {
        source.meter_numerator != 4
            || source.meter_denominator != 4
            || source.ticks_per_beat == 0
            || source.hits.is_empty()
    }) {
        return Err(WarmUpError::IncompatibleSource);
    }

    let mut events: Vec<(u32, u8, TrackEventKind<'static>)> = vec![
        (
            0,
            0,
            TrackEventKind::Meta(MetaMessage::TrackName(b"Personal warm-up")),
        ),
        (
            0,
            0,
            TrackEventKind::Meta(MetaMessage::Tempo(u24::new(60_000_000 / bpm))),
        ),
        (
            0,
            0,
            TrackEventKind::Meta(MetaMessage::TimeSignature(4, 2, 24, 8)),
        ),
    ];
    let mut section_start = 0u32;
    for source in sources {
        let last_beat = source.hits.iter().map(|hit| hit.beat).fold(0.0, f64::max);
        let bars =
            (((last_beat / f64::from(BEATS_PER_BAR)).floor() as u32) + 1).min(BARS_PER_SOURCE);
        let section_ticks = bars * BEATS_PER_BAR * PPQ;
        for hit in source
            .hits
            .iter()
            .filter(|hit| hit.beat >= 0.0 && hit.beat < f64::from(bars * BEATS_PER_BAR))
        {
            let local_tick = (hit.beat * f64::from(PPQ)).round() as u32;
            let start = section_start + local_tick;
            let duration = hit
                .raw_duration_ticks
                .map(|ticks| {
                    (ticks as f64 * f64::from(PPQ) / f64::from(source.ticks_per_beat)).round()
                        as u32
                })
                .unwrap_or(PPQ / 4)
                .max(1);
            let end = (start + duration).min(section_start + section_ticks);
            if end <= start {
                continue;
            }
            let channel = u4::new(hit.channel.min(15));
            let key = u7::new(hit.note.min(127));
            let lyric = match hit.hand {
                Hand::R => b"R".as_slice(),
                Hand::L => b"L".as_slice(),
                // Onset-rank pairing needs a placeholder for every
                // simultaneous non-hand stroke, including kick notes.
                Hand::Unknown => b"F".as_slice(),
            };
            events.push((start, 1, TrackEventKind::Meta(MetaMessage::Lyric(lyric))));
            events.push((
                start,
                2,
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOn {
                        key,
                        vel: u7::new(hit.velocity.clamp(1, 127)),
                    },
                },
            ));
            events.push((
                end,
                0,
                TrackEventKind::Midi {
                    channel,
                    message: MidiMessage::NoteOff {
                        key,
                        vel: u7::new(0),
                    },
                },
            ));
        }
        section_start += section_ticks;
    }
    events.push((
        section_start,
        3,
        TrackEventKind::Meta(MetaMessage::EndOfTrack),
    ));
    events.sort_by_key(|(tick, priority, _)| (*tick, *priority));
    let mut previous = 0;
    let track = events
        .into_iter()
        .map(|(tick, _, kind)| {
            let event = TrackEvent {
                delta: u28::new(tick - previous),
                kind,
            };
            previous = tick;
            event
        })
        .collect();
    let smf = Smf {
        header: Header {
            format: Format::SingleTrack,
            timing: Timing::Metrical(u15::new(PPQ as u16)),
        },
        tracks: vec![track],
    };
    let mut bytes = Vec::new();
    smf.write_std(&mut bytes)
        .map_err(|error| WarmUpError::Write(error.to_string()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_midi;

    #[test]
    fn composite_round_trips_with_sticking_and_finite_bars() {
        let source = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f01_singles_quarters.mid"),
            "singles.mid",
            None,
        )
        .unwrap();
        let bytes = assemble(&[source.clone(), source], 72).unwrap();
        let composite = parse_midi(&bytes, "warm-up.mid", None).unwrap();
        assert!((composite.tempo_bpm - 72.0).abs() < 0.001);
        assert_eq!(composite.meter_numerator, 4);
        assert!(composite.hits.len() > 8);
        assert!(composite.hits.iter().any(|hit| hit.beat >= 8.0));
        assert!(composite.hits.iter().all(|hit| hit.beat < 16.0));
        assert_eq!(composite.hits[0].note, 38);
        assert_eq!(composite.hits[0].hand, Hand::R);
    }

    #[test]
    fn simultaneous_kick_and_hand_notes_keep_their_sticking() {
        let source = parse_midi(
            include_bytes!("../../../web/public/exercises/rudiments/f07_singles_kick_quarters.mid"),
            "coordination.mid",
            None,
        )
        .unwrap();
        let expected = source
            .hits
            .iter()
            .filter(|hit| hit.beat < 8.0)
            .map(|hit| (hit.beat, hit.note, hit.hand))
            .collect::<Vec<_>>();
        assert!(expected.windows(2).any(|pair| pair[0].0 == pair[1].0));
        let composite = parse_midi(&assemble(&[source], 60).unwrap(), "warm-up.mid", None).unwrap();
        let actual = composite
            .hits
            .iter()
            .map(|hit| (hit.beat, hit.note, hit.hand))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }
}
