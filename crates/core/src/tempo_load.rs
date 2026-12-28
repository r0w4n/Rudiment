//! Tempo and limb-load calibration (issue #715).
//!
//! The difficulty vector is measured at a fixed 120 BPM reference so tempo
//! never masquerades as note difficulty. This module answers the separate
//! practice question: what hand and foot rates does the authored material ask
//! for at its foundation, gig-ready and stretch benchmarks?
//!
//! For each target tempo it reports:
//! - sustained and burst (busiest one-second window) rates for RH, LH, foot,
//!   hands, feet and all onsets;
//! - simultaneous hits collapsed to unique onset ticks for all onset rates;
//! - the shortest grace interval in milliseconds, kept separate from the
//!   sustained hand rate.
//!
//! The rates are musical targets derived from the score, not a claim that any
//! electronic trigger, fixed polling loop or audio device can resolve a fixed
//! interval.

use crate::{Exercise, Hand, Instrument};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const TEMPO_LOAD_SCHEMA_VERSION: u16 = 1;
pub const TEMPO_LOAD_METHOD: &str = "Rates per second use unique onset ticks (simultaneous hits collapsed) over the authored bar span at each target BPM. Burst is the busiest one-second window. The shortest grace interval is the smallest positive tick gap from a grace stroke to the next same-instrument stroke, converted to milliseconds separately; it is a score target, not a claim that any electronic trigger can resolve a fixed interval.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimbRates {
    pub rh: f64,
    pub lh: f64,
    pub foot: f64,
    pub hands: f64,
    pub feet: f64,
    pub aggregate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExerciseLoad {
    pub sustained_per_s: LimbRates,
    pub burst_per_s: LimbRates,
    pub shortest_grace_interval_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempoLoadRow {
    pub id: String,
    pub difficulty: String,
    pub benchmark: String,
    pub starting_bpm: u16,
    pub bpm: u16,
    pub sustained_per_s: LimbRates,
    pub burst_per_s: LimbRates,
    pub shortest_grace_interval_ms: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TempoLoadTable {
    pub schema_version: u16,
    pub method: String,
    pub rows: Vec<TempoLoadRow>,
}

fn is_foot(hit: &crate::ExpectedHit) -> bool {
    matches!(hit.instrument, Instrument::Kick | Instrument::PedalHat)
        || hit.articulation == crate::Articulation::Pedal
        || hit.hand == Hand::Unknown
}

fn peak_per_second(ticks: &BTreeSet<u64>, ticks_per_beat: u16, bpm: f64) -> f64 {
    if ticks.is_empty() {
        return 0.0;
    }
    let seconds_per_tick = 60.0 / (bpm.max(1.0) * f64::from(ticks_per_beat));
    let times: Vec<f64> = ticks
        .iter()
        .map(|tick| *tick as f64 * seconds_per_tick)
        .collect();
    let mut best = 0usize;
    let mut end = 0usize;
    for start in 0..times.len() {
        if end < start {
            end = start;
        }
        while end < times.len() && times[end] < times[start] + 1.0 {
            end += 1;
        }
        best = best.max(end - start);
    }
    best as f64
}

fn rates(
    rh: &BTreeSet<u64>,
    lh: &BTreeSet<u64>,
    foot: &BTreeSet<u64>,
    hands: &BTreeSet<u64>,
    feet: &BTreeSet<u64>,
    all: &BTreeSet<u64>,
    duration_seconds: f64,
) -> LimbRates {
    let sustained = |ticks: &BTreeSet<u64>| round6(ticks.len() as f64 / duration_seconds.max(1e-9));
    LimbRates {
        rh: sustained(rh),
        lh: sustained(lh),
        foot: sustained(foot),
        hands: sustained(hands),
        feet: sustained(feet),
        aggregate: sustained(all),
    }
}

#[allow(clippy::too_many_arguments)]
fn peak_rates(
    rh: &BTreeSet<u64>,
    lh: &BTreeSet<u64>,
    foot: &BTreeSet<u64>,
    hands: &BTreeSet<u64>,
    feet: &BTreeSet<u64>,
    all: &BTreeSet<u64>,
    ticks_per_beat: u16,
    bpm: f64,
) -> LimbRates {
    LimbRates {
        rh: round6(peak_per_second(rh, ticks_per_beat, bpm)),
        lh: round6(peak_per_second(lh, ticks_per_beat, bpm)),
        foot: round6(peak_per_second(foot, ticks_per_beat, bpm)),
        hands: round6(peak_per_second(hands, ticks_per_beat, bpm)),
        feet: round6(peak_per_second(feet, ticks_per_beat, bpm)),
        aggregate: round6(peak_per_second(all, ticks_per_beat, bpm)),
    }
}

pub fn measure(exercise: &Exercise, bpm: f64) -> ExerciseLoad {
    let bpm = bpm.max(1.0);
    let ticks_per_beat = exercise.ticks_per_beat;
    let duration_beats = exercise.end_tick as f64 / f64::from(ticks_per_beat);
    let duration_seconds = duration_beats * 60.0 / bpm;

    let mut rh = BTreeSet::new();
    let mut lh = BTreeSet::new();
    let mut foot = BTreeSet::new();
    let mut hands = BTreeSet::new();
    let mut feet = BTreeSet::new();
    let mut all = BTreeSet::new();
    for hit in &exercise.hits {
        all.insert(hit.tick);
        if is_foot(hit) {
            foot.insert(hit.tick);
            feet.insert(hit.tick);
        } else {
            hands.insert(hit.tick);
            match hit.hand {
                Hand::R => {
                    rh.insert(hit.tick);
                }
                Hand::L => {
                    lh.insert(hit.tick);
                }
                Hand::Unknown => {}
            }
        }
    }

    let sustained_per_s = rates(&rh, &lh, &foot, &hands, &feet, &all, duration_seconds);
    let burst_per_s = peak_rates(&rh, &lh, &foot, &hands, &feet, &all, ticks_per_beat, bpm);

    let mut shortest_grace_ticks: Option<u64> = None;
    for grace in exercise.hits.iter().filter(|hit| hit.grace) {
        let next = exercise
            .hits
            .iter()
            .filter(|candidate| {
                candidate.tick > grace.tick
                    && candidate.note == grace.note
                    && candidate.channel == grace.channel
            })
            .map(|candidate| candidate.tick - grace.tick)
            .min();
        if let Some(delta) = next {
            shortest_grace_ticks = Some(shortest_grace_ticks.map_or(delta, |best| best.min(delta)));
        }
    }
    let shortest_grace_interval_ms = shortest_grace_ticks
        .map(|ticks| round6(ticks as f64 * 60_000.0 / (bpm * f64::from(ticks_per_beat))));

    ExerciseLoad {
        sustained_per_s,
        burst_per_s,
        shortest_grace_interval_ms,
    }
}

pub fn row(
    exercise: &Exercise,
    id: &str,
    difficulty: &str,
    benchmark: &str,
    bpm: u16,
) -> TempoLoadRow {
    let load = measure(exercise, f64::from(bpm));
    TempoLoadRow {
        id: id.to_string(),
        difficulty: difficulty.to_string(),
        benchmark: benchmark.to_string(),
        starting_bpm: exercise.tempo_bpm.round() as u16,
        bpm,
        sustained_per_s: load.sustained_per_s,
        burst_per_s: load.burst_per_s,
        shortest_grace_interval_ms: load.shortest_grace_interval_ms,
    }
}

fn round6(value: f64) -> f64 {
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}
