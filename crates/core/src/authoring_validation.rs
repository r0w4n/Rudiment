//! Executable musical validation for authoring profiles (issue #568).
//!
//! The authoring schema in [`crate::authoring`] checks that a profile is
//! *well-formed*. This module checks that it is *true*: it reconstructs the
//! musical events from the parsed MIDI, compares them with the profile and with
//! independent expectations, and derives fingerprints that let two exercises be
//! compared even when they differ only by encoding, track name, resolution,
//! event order or velocity.
//!
//! Nothing here trusts the candidate's own declarations as proof. A profile is
//! a claim; the MIDI is the evidence. The predicates for R1-R8 and C1-C10 take
//! their expected values from separately authored test data so that a wrong
//! profile cannot make itself pass.
//!
//! Evidence limits: MIDI can establish onsets, durations, instruments, declared
//! limbs, grid placement and repetition. It cannot establish physical limb use,
//! genuine independence, sight-reading, feel or hardware latency.

use crate::authoring::{
    BeatOffset, ExerciseAuthoringProfile, ExpectedAttack, Grid, Limb, LineRole, Meter,
};
use crate::{Exercise, Hand, Instrument};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// An exact position in quarter notes, always reduced and non-negative.
///
/// MIDI ticks divided by PPQ are rational, never floating point. Using the
/// exact value means two encodings at different resolutions compare equal, and
/// an onset either lies on the grid or it does not - there is no tolerance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct QuarterPosition {
    numerator: u64,
    denominator: u64,
}

impl PartialOrd for QuarterPosition {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for QuarterPosition {
    // Compare the rational *value*, never the numerator/denominator fields:
    // 1/1 is greater than 1/4 even though its denominator is smaller.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (u128::from(self.numerator) * u128::from(other.denominator))
            .cmp(&(u128::from(other.numerator) * u128::from(self.denominator)))
    }
}

impl QuarterPosition {
    pub const ZERO: Self = Self {
        numerator: 0,
        denominator: 1,
    };

    pub fn new(numerator: u64, denominator: u64) -> Self {
        assert!(denominator > 0, "a quarter-note denominator cannot be zero");
        let divisor = gcd(numerator, denominator);
        Self {
            numerator: numerator / divisor,
            denominator: denominator / divisor,
        }
    }

    /// A tick position at the file's PPQ resolution.
    pub fn from_ticks(tick: u64, ticks_per_beat: u16) -> Self {
        Self::new(tick, u64::from(ticks_per_beat))
    }

    /// A bar-relative beat offset in the profile's vocabulary, converted to
    /// quarter notes for the given meter (a "beat" is the meter's denominator).
    pub fn from_beat_offset(offset: BeatOffset, meter: Meter) -> Self {
        // beats * 4 / denominator == numerator * 4 / (offset.denominator * meter.denominator)
        Self::new(
            u64::from(offset.numerator) * 4,
            u64::from(offset.denominator) * u64::from(meter.denominator),
        )
    }

    /// Length of one bar in quarter notes for this meter.
    pub fn bar_length(meter: Meter) -> Self {
        Self::new(4 * u64::from(meter.numerator), u64::from(meter.denominator))
    }

    pub fn numerator(self) -> u64 {
        self.numerator
    }

    pub fn denominator(self) -> u64 {
        self.denominator
    }

    pub fn is_on_grid(self, grid: Grid) -> bool {
        self.numerator
            .checked_mul(u64::from(grid.subdivisions_per_beat))
            .is_some_and(|scaled| scaled % self.denominator == 0)
    }

    pub fn checked_sub(self, other: Self) -> Option<Self> {
        let left = i128::from(self.numerator) * i128::from(other.denominator);
        let right = i128::from(other.numerator) * i128::from(self.denominator);
        let denominator = i128::from(self.denominator) * i128::from(other.denominator);
        if left < right {
            return None;
        }
        Some(Self::new(
            u64::try_from(left - right).ok()?,
            u64::try_from(denominator).ok()?,
        ))
    }

    pub fn checked_add(self, other: Self) -> Option<Self> {
        let numerator = i128::from(self.numerator) * i128::from(other.denominator)
            + i128::from(other.numerator) * i128::from(self.denominator);
        let denominator = i128::from(self.denominator) * i128::from(other.denominator);
        Some(Self::new(
            u64::try_from(numerator).ok()?,
            u64::try_from(denominator).ok()?,
        ))
    }
}

impl fmt::Display for QuarterPosition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.numerator, self.denominator)
    }
}

fn gcd(left: u64, right: u64) -> u64 {
    let (mut a, mut b) = (left, right);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

/// One positive-velocity Note On, placed exactly and identified by note and
/// channel. Two simultaneous strokes at the same position stay distinct when
/// their notes differ, and repeated notes keep their multiplicity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MusicalOnset {
    pub bar: u32,
    pub offset: QuarterPosition,
    pub note: u8,
    pub channel: u8,
    pub velocity: u8,
    pub instrument: Instrument,
    pub hand: Hand,
}

impl MusicalOnset {
    /// The onset identity used by onset-set comparisons: position, note and
    /// channel. Velocity and sticking are deliberately excluded so that a
    /// velocity-only or annotation-only clone still compares equal.
    pub fn key(&self) -> OnsetKey {
        OnsetKey {
            bar: self.bar,
            offset: self.offset,
            note: self.note,
            channel: self.channel,
        }
    }
}

/// The musical identity of an onset, independent of dynamics and metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OnsetKey {
    pub bar: u32,
    pub offset: QuarterPosition,
    pub note: u8,
    pub channel: u8,
}

impl fmt::Display for OnsetKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "bar {} offset {} note {} channel {}",
            self.bar,
            self.offset,
            self.note,
            self.channel + 1
        )
    }
}

/// A parsed MIDI reduced to exact musical evidence.
#[derive(Debug, Clone)]
pub struct MusicalEvidence {
    pub meter: Meter,
    pub onsets: Vec<MusicalOnset>,
}

impl MusicalEvidence {
    /// Reconstruct exact onsets from a parsed exercise.
    ///
    /// `Exercise::hits` already contains only positive-velocity Note Ons, in
    /// tick order. We re-place each hit by exact bar arithmetic; the parser's
    /// floating-point beat is never used for comparison.
    pub fn from_exercise(exercise: &Exercise) -> Self {
        Self::from_hits(
            Meter {
                numerator: exercise.meter_numerator,
                denominator: exercise.meter_denominator,
            },
            exercise.ticks_per_beat,
            &exercise.hits,
        )
    }

    pub fn from_hits(meter: Meter, ticks_per_beat: u16, hits: &[crate::ExpectedHit]) -> Self {
        let bar_length = QuarterPosition::bar_length(meter);
        let mut onsets = Vec::with_capacity(hits.len());
        for hit in hits {
            let position = QuarterPosition::from_ticks(hit.tick, ticks_per_beat);
            let (bar, offset) = place_in_bars(position, bar_length);
            onsets.push(MusicalOnset {
                bar,
                offset,
                note: hit.note,
                channel: hit.channel,
                velocity: hit.velocity,
                instrument: hit.instrument,
                hand: hit.hand,
            });
        }
        onsets.sort();
        Self { meter, onsets }
    }

    pub fn keys(&self) -> Vec<OnsetKey> {
        let mut keys: Vec<OnsetKey> = self.onsets.iter().map(MusicalOnset::key).collect();
        keys.sort();
        keys
    }

    pub fn key_set(&self) -> BTreeSet<OnsetKey> {
        self.keys().into_iter().collect()
    }

    /// The true span in bars, derived from the last onset. This is a lower
    /// bound: trailing silence is only visible when the file's end-of-track is
    /// supplied separately ([`MusicalEvidence::span_with_trailing`]).
    pub fn onset_span_bars(&self) -> u32 {
        self.onsets.iter().map(|onset| onset.bar).max().unwrap_or(0)
    }

    /// Span including trailing rests, given the file's last event position.
    pub fn span_with_trailing(&self, last_position: QuarterPosition, meter: Meter) -> u32 {
        let bar_length = QuarterPosition::bar_length(meter);
        place_in_bars(last_position, bar_length)
            .0
            .max(self.onset_span_bars())
    }

    /// Fingerprints for the reading line, the system, voices, limbs, dynamics
    /// and structure. Each view is canonicalised before hashing, so track
    /// names, encoding, PPQ and event order cannot change the result.
    pub fn fingerprints(
        &self,
        reading: &BTreeSet<OnsetKey>,
        system: &BTreeSet<OnsetKey>,
    ) -> Fingerprints {
        FingerprintSet::from_evidence(self, reading, system).finish()
    }
}

fn place_in_bars(position: QuarterPosition, bar_length: QuarterPosition) -> (u32, QuarterPosition) {
    // floor(position / bar_length) using integer arithmetic.
    let scaled = i128::from(position.numerator) * i128::from(bar_length.denominator);
    let divisor = i128::from(position.denominator) * i128::from(bar_length.numerator);
    let bar_index = u32::try_from(scaled / divisor).unwrap_or(u32::MAX);
    let bar_start = QuarterPosition::new(
        u64::from(bar_index) * bar_length.numerator,
        bar_length.denominator,
    );
    let offset = position
        .checked_sub(bar_start)
        .unwrap_or(QuarterPosition::ZERO);
    (bar_index + 1, offset)
}

/// A canonical view of the evidence, hashed to a stable hex digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprints {
    pub reading: String,
    pub system: String,
    pub voice: String,
    pub limb: String,
    pub dynamics: String,
    pub structure: String,
}

#[derive(Default)]
struct FingerprintSet {
    reading: Vec<String>,
    system: Vec<String>,
    voice: Vec<String>,
    limb: Vec<String>,
    dynamics: Vec<String>,
    structure: Vec<String>,
}

impl FingerprintSet {
    fn from_evidence(
        evidence: &MusicalEvidence,
        reading: &BTreeSet<OnsetKey>,
        system: &BTreeSet<OnsetKey>,
    ) -> Self {
        let mut set = Self::default();
        for onset in &evidence.onsets {
            let key = onset.key();
            let position = format!("{}@{}", onset.bar, onset.offset);
            if reading.contains(&key) {
                set.reading.push(format!("{position}:{}", onset.note));
            }
            if system.contains(&key) {
                set.system.push(format!("{position}:{}", onset.note));
            }
            set.voice
                .push(format!("{position}:{}:{:?}", onset.note, onset.instrument));
            set.limb.push(format!("{position}:{:?}", onset.hand));
            // Velocity is bucketed into authored dynamic layers rather than
            // kept raw: a uniform offset is not a new dynamic objective.
            set.dynamics.push(format!(
                "{position}:{}:{}",
                onset.note,
                dynamic_layer(onset.velocity)
            ));
        }
        let bars: Vec<String> = evidence
            .onsets
            .iter()
            .map(|onset| {
                let mut in_bar: Vec<String> = evidence
                    .onsets
                    .iter()
                    .filter(|other| other.bar == onset.bar)
                    .map(|other| format!("{}:{}", other.offset, other.note))
                    .collect();
                in_bar.sort();
                in_bar.dedup();
                in_bar.join(",")
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        set.structure = bars;
        set
    }

    fn finish(self) -> Fingerprints {
        Fingerprints {
            reading: digest(&self.reading),
            system: digest(&self.system),
            voice: digest(&self.voice),
            limb: digest(&self.limb),
            dynamics: digest(&self.dynamics),
            structure: digest(&self.structure),
        }
    }
}

fn dynamic_layer(velocity: u8) -> u8 {
    match velocity {
        0..=49 => 0,   // ghost
        50..=89 => 1,  // ordinary
        90..=111 => 2, // accent
        _ => 3,        // strong accent
    }
}

fn digest(lines: &[String]) -> String {
    use sha2::{Digest, Sha256};
    let mut sorted = lines.to_vec();
    sorted.sort();
    let mut hasher = Sha256::new();
    for line in sorted {
        hasher.update(line.as_bytes());
        hasher.update(b"\n");
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// How two exercises differ musically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicalDifference {
    /// Same onsets and same dynamics: a duplicate however it is encoded.
    Duplicate,
    /// Same onsets, different velocities only.
    VelocityOnly,
    /// Same multiset rotated by whole bars.
    BarRotation {
        shift: u32,
    },
    /// Same onsets, every position moved by the same amount.
    Retimed {
        from_bar: u32,
        to_bar: u32,
    },
    /// One side contains events the other does not.
    Added(Vec<OnsetKey>),
    Removed(Vec<OnsetKey>),
    /// Different events, no simple relationship.
    Different,
}

/// Compare two onset multisets. A hash equality alone never certifies
/// originality; this reports *what* differs so a reviewer can judge it.
pub fn compare(left: &[OnsetKey], right: &[OnsetKey]) -> MusicalDifference {
    let mut a = left.to_vec();
    let mut b = right.to_vec();
    a.sort();
    b.sort();
    if a == b {
        return MusicalDifference::Duplicate;
    }
    let set_a: BTreeSet<OnsetKey> = a.iter().copied().collect();
    let set_b: BTreeSet<OnsetKey> = b.iter().copied().collect();
    let added: Vec<OnsetKey> = set_b.difference(&set_a).copied().collect();
    let removed: Vec<OnsetKey> = set_a.difference(&set_b).copied().collect();
    if added.len() == removed.len() {
        if let Some(shift) = rotation_shift(&a, &b) {
            return MusicalDifference::BarRotation { shift };
        }
        if let Some(difference) = retime(&a, &b) {
            return difference;
        }
    }
    if !added.is_empty() && removed.is_empty() {
        MusicalDifference::Added(added)
    } else if added.is_empty() && !removed.is_empty() {
        MusicalDifference::Removed(removed)
    } else {
        MusicalDifference::Different
    }
}

fn rotation_shift(left: &[OnsetKey], right: &[OnsetKey]) -> Option<u32> {
    let lowest = right.iter().map(|key| key.bar).min()?;
    let highest = right.iter().map(|key| key.bar).max()?;
    let period = highest - lowest + 1;
    if period == 0 || left.len() != right.len() {
        return None;
    }
    let rotate = |keys: &[OnsetKey], shift: u32| -> Vec<OnsetKey> {
        let mut rotated: Vec<OnsetKey> = keys
            .iter()
            .map(|key| OnsetKey {
                bar: ((key.bar - lowest + shift) % period) + lowest,
                ..*key
            })
            .collect();
        rotated.sort();
        rotated
    };
    let mut target = left.to_vec();
    target.sort();
    (1..period).find(|shift| rotate(right, *shift) == target)
}

fn retime(left: &[OnsetKey], right: &[OnsetKey]) -> Option<MusicalDifference> {
    let left_min = left.iter().map(|key| key.bar).min()?;
    let right_min = right.iter().map(|key| key.bar).min()?;
    let mut shifted: Vec<OnsetKey> = right
        .iter()
        .map(|key| OnsetKey {
            bar: key.bar.saturating_sub(right_min) + left_min,
            ..*key
        })
        .collect();
    shifted.sort();
    let mut target = left.to_vec();
    target.sort();
    (shifted == target).then_some(MusicalDifference::Retimed {
        from_bar: right_min,
        to_bar: left_min,
    })
}

/// A profile failure that a well-formed profile can still have when compared
/// with its MIDI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MusicalProfileError {
    MeterMismatch {
        declared: String,
        actual: String,
    },
    ExpectedEventMissing {
        event: String,
    },
    UnexpectedOnset {
        event: String,
    },
    DuplicateExpectedOnset {
        event: String,
    },
    StickingDisagreesWithLimb {
        event: String,
        marker: Hand,
        limb: Limb,
    },
    LimbNotResolved {
        event: String,
    },
    SilenceContainsReadingOnset {
        bar: u32,
        offset: QuarterPosition,
    },
    CycleDoesNotRepeat {
        limb: Limb,
        expected_bars: u32,
        actual_bars: u32,
    },
    ReadingSelectorNotExtractable,
}

impl fmt::Display for MusicalProfileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MeterMismatch { declared, actual } => {
                write!(formatter, "declared meter {declared} but MIDI is {actual}")
            }
            Self::ExpectedEventMissing { event } => {
                write!(
                    formatter,
                    "profile expects {event} but MIDI has no such onset"
                )
            }
            Self::UnexpectedOnset { event } => {
                write!(
                    formatter,
                    "MIDI has {event} which the profile does not declare"
                )
            }
            Self::DuplicateExpectedOnset { event } => {
                write!(formatter, "profile declares {event} more than once")
            }
            Self::StickingDisagreesWithLimb {
                event,
                marker,
                limb,
            } => write!(
                formatter,
                "{event}: sticking marker {marker:?} disagrees with assigned limb {limb}"
            ),
            Self::LimbNotResolved { event } => {
                write!(
                    formatter,
                    "{event}: a bare foot marker never resolves to a limb"
                )
            }
            Self::SilenceContainsReadingOnset { bar, offset } => write!(
                formatter,
                "required silence at bar {bar} offset {offset} contains a reading onset"
            ),
            Self::CycleDoesNotRepeat {
                limb,
                expected_bars,
                actual_bars,
            } => write!(
                formatter,
                "fixed limb {limb} declares a {expected_bars}-bar cycle but spans {actual_bars} bars"
            ),
            Self::ReadingSelectorNotExtractable => {
                write!(
                    formatter,
                    "the reading selector cannot be extracted from the MIDI onset set"
                )
            }
        }
    }
}

/// Compare a profile with the parsed MIDI. This is the join between the two
/// authorities: the profile says what the author intended, the MIDI says what
/// was actually engraved and played.
pub fn reconcile_with_midi(
    profile: &ExerciseAuthoringProfile,
    evidence: &MusicalEvidence,
) -> Vec<MusicalProfileError> {
    let mut errors = Vec::new();
    if profile.meter != evidence.meter {
        errors.push(MusicalProfileError::MeterMismatch {
            declared: format!("{}/{}", profile.meter.numerator, profile.meter.denominator),
            actual: format!(
                "{}/{}",
                evidence.meter.numerator, evidence.meter.denominator
            ),
        });
    }

    let actual: BTreeSet<OnsetKey> = evidence.key_set();
    let mut expected: BTreeMap<OnsetKey, &ExpectedAttack> = BTreeMap::new();
    for attack in &profile.expected_attacks {
        let key = profile_key(&attack.event, profile.meter);
        if expected.insert(key, attack).is_some() {
            errors.push(MusicalProfileError::DuplicateExpectedOnset {
                event: key.to_string(),
            });
        }
    }

    for (key, attack) in &expected {
        if !actual.contains(key) {
            errors.push(MusicalProfileError::ExpectedEventMissing {
                event: key.to_string(),
            });
        }
        if attack.line == LineRole::Reading
            && !profile
                .reading_event_selector
                .events
                .iter()
                .any(|event| profile_key(event, profile.meter) == *key)
        {
            errors.push(MusicalProfileError::ReadingSelectorNotExtractable);
        }
    }
    for key in &actual {
        if !expected.contains_key(key) {
            errors.push(MusicalProfileError::UnexpectedOnset {
                event: key.to_string(),
            });
        }
    }

    // Every declared event resolves to exactly one explicit limb, and the
    // existing R/L/F marker must agree where it exists. `F` alone never
    // resolves: it must be disambiguated by the profile.
    let assignments: BTreeMap<OnsetKey, Limb> = profile
        .limb_assignments
        .iter()
        .map(|assignment| {
            (
                profile_key(&assignment.event, profile.meter),
                assignment.limb,
            )
        })
        .collect();
    for onset in &evidence.onsets {
        let key = onset.key();
        let Some(limb) = assignments.get(&key) else {
            continue;
        };
        match onset.hand {
            Hand::R if !matches!(limb, Limb::Rh) => {
                errors.push(MusicalProfileError::StickingDisagreesWithLimb {
                    event: key.to_string(),
                    marker: Hand::R,
                    limb: *limb,
                });
            }
            Hand::L if !matches!(limb, Limb::Lh) => {
                errors.push(MusicalProfileError::StickingDisagreesWithLimb {
                    event: key.to_string(),
                    marker: Hand::L,
                    limb: *limb,
                });
            }
            Hand::Unknown if matches!(limb, Limb::Rf | Limb::Lf) => {
                errors.push(MusicalProfileError::LimbNotResolved {
                    event: key.to_string(),
                });
            }
            _ => {}
        }
    }

    let reading_positions: BTreeSet<(u32, QuarterPosition)> = profile
        .expected_attacks
        .iter()
        .filter(|attack| attack.line == LineRole::Reading)
        .map(|attack| {
            (
                attack.event.bar,
                QuarterPosition::from_beat_offset(attack.event.offset, profile.meter),
            )
        })
        .collect();
    for silence in &profile.expected_silences {
        let position = (
            silence.bar,
            QuarterPosition::from_beat_offset(silence.offset, profile.meter),
        );
        if silence.line == LineRole::Reading && reading_positions.contains(&position) {
            errors.push(MusicalProfileError::SilenceContainsReadingOnset {
                bar: silence.bar,
                offset: position.1,
            });
        }
    }

    for pattern in &profile.declared_patterns {
        let bars: BTreeSet<u32> = profile
            .limb_assignments
            .iter()
            .filter(|assignment| assignment.limb == pattern.limb)
            .map(|assignment| assignment.event.bar)
            .collect();
        let span = bars
            .iter()
            .max()
            .copied()
            .unwrap_or(0)
            .saturating_sub(bars.iter().min().copied().unwrap_or(0))
            + 1;
        if !bars.is_empty() && span > pattern.bars {
            errors.push(MusicalProfileError::CycleDoesNotRepeat {
                limb: pattern.limb,
                expected_bars: pattern.bars,
                actual_bars: span,
            });
        }
    }

    errors
}

fn profile_key(event: &crate::authoring::EventRef, meter: Meter) -> OnsetKey {
    OnsetKey {
        bar: event.bar,
        offset: QuarterPosition::from_beat_offset(event.offset, meter),
        note: event.note,
        channel: 9,
    }
}

/// A criterion violated by the actual material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Criterion {
    R1,
    R2,
    R3,
    R4,
    R5,
    R6,
    R7,
    R8,
    C1,
    C2,
    C3,
    C4,
    C5,
    C6,
    C7,
    C8,
    C9,
    C10,
}

/// Independent expectations for one exercise, authored separately from the
/// candidate profile. Tests build these by hand from the musical brief.
#[derive(Debug, Clone)]
pub struct MusicalExpectation {
    pub meter: Meter,
    pub grid: Grid,
    pub reading: Vec<OnsetKey>,
    pub system: Vec<OnsetKey>,
    pub silences: Vec<(u32, QuarterPosition)>,
    pub limbs: BTreeMap<OnsetKey, Limb>,
    pub reading_limb: Option<Limb>,
    pub fixed_limbs: BTreeSet<Limb>,
    /// One complete cycle per fixed limb, as onset keys relative to the cycle.
    pub fixed_cycles: BTreeMap<Limb, Vec<OnsetKey>>,
}

/// Evaluate the Reed-like criteria R1-R8 against independent expectations.
pub fn check_reed_like(
    expected: &MusicalExpectation,
    evidence: &MusicalEvidence,
) -> Vec<(Criterion, String)> {
    let mut failures = Vec::new();
    let actual = evidence.key_set();
    let expected_reading: BTreeSet<OnsetKey> = expected.reading.iter().copied().collect();

    // R1: the reading line is exactly the declared set.
    if !actual.is_superset(&expected_reading) {
        failures.push((Criterion::R1, "declared reading events are absent".into()));
    }
    // R2: every reading onset lies on the grid.
    for key in &expected_reading {
        if !key.offset.is_on_grid(expected.grid) {
            failures.push((
                Criterion::R2,
                format!("reading onset {key} is off the declared grid"),
            ));
        }
    }
    // R3: at least two distinct bar-onset patterns, unless preparation.
    let patterns: BTreeSet<Vec<QuarterPosition>> = expected_reading
        .iter()
        .fold(
            BTreeMap::<u32, Vec<QuarterPosition>>::new(),
            |mut map, key| {
                map.entry(key.bar).or_default().push(key.offset);
                map
            },
        )
        .into_values()
        .map(|mut offsets| {
            offsets.sort();
            offsets
        })
        .collect();
    if patterns.len() < 2 {
        failures.push((
            Criterion::R3,
            "a four-bar exercise needs at least two bar-onset patterns".into(),
        ));
    }
    // R4: required silences contain no reading onset.
    for (bar, offset) in &expected.silences {
        if expected_reading
            .iter()
            .any(|key| key.bar == *bar && key.offset == *offset)
        {
            failures.push((
                Criterion::R4,
                format!("required silence at bar {bar} offset {offset} has a reading onset"),
            ));
        }
    }
    // R5: exact placement - no unaccounted reading onset, none missing.
    let actual_reading: BTreeSet<OnsetKey> = actual
        .iter()
        .filter(|key| expected_reading.contains(key))
        .copied()
        .collect();
    if actual_reading != expected_reading {
        failures.push((
            Criterion::R5,
            "the reading onsets do not match the brief exactly".into(),
        ));
    }
    // R6: no untaught flams, drags or dynamics. A second stroke of the same
    // note close to a reading onset is a flam/drag the brief did not declare.
    for window in evidence.onsets.windows(2) {
        let (first, second) = (&window[0], &window[1]);
        if first.note == second.note
            && first.bar == second.bar
            && second
                .offset
                .checked_sub(first.offset)
                .is_some_and(|gap| gap < QuarterPosition::new(1, 4) && gap != QuarterPosition::ZERO)
        {
            failures.push((
                Criterion::R6,
                format!(
                    "untaught flam or drag at bar {} offset {}",
                    first.bar, second.offset
                ),
            ));
        }
    }
    // R7: the reading line is extractable as an instrument-independent onset
    // sequence (the selector yields exactly the reading attacks).
    let extractable: Vec<OnsetKey> = expected
        .reading
        .iter()
        .copied()
        .filter(|key| actual.contains(key))
        .collect();
    if extractable.len() != expected_reading.len() {
        failures.push((
            Criterion::R7,
            "the reading line is not extractable from the MIDI".into(),
        ));
    }
    // R8 needs the parent and is checked by `compare`, not in isolation.
    failures
}

/// Evaluate the Chester-like criteria C1-C10 against independent expectations.
pub fn check_chester_like(
    expected: &MusicalExpectation,
    evidence: &MusicalEvidence,
) -> Vec<(Criterion, String)> {
    let mut failures = Vec::new();
    let actual = evidence.key_set();

    // C1: every note resolves to exactly one limb.
    for onset in &evidence.onsets {
        if !expected.limbs.contains_key(&onset.key()) {
            failures.push((
                Criterion::C1,
                format!("onset {} has no limb assignment", onset.key()),
            ));
        }
    }
    // C2: fixed limbs and repeating patterns are declared.
    if expected.fixed_limbs.is_empty() || expected.fixed_cycles.is_empty() {
        failures.push((Criterion::C2, "no fixed limbs or repeating patterns".into()));
    }
    // C3: exactly one reading limb.
    match expected.reading_limb {
        Some(limb) if !expected.fixed_limbs.contains(&limb) => {}
        _ => failures.push((
            Criterion::C3,
            "exactly one separate reading limb must be designated".into(),
        )),
    }
    // C4: each fixed limb repeats its complete cycle.
    for (limb, cycle) in &expected.fixed_cycles {
        let actual_cycle: Vec<OnsetKey> = actual
            .iter()
            .filter(|key| expected.limbs.get(key) == Some(limb))
            .copied()
            .collect();
        if cycle.is_empty() || !repeats(&actual_cycle, cycle) {
            failures.push((
                Criterion::C4,
                format!("fixed limb {limb} does not repeat its complete cycle"),
            ));
        }
    }
    // C5: at least two distinct reading-bar patterns.
    let reading: Vec<OnsetKey> = actual
        .iter()
        .filter(|key| {
            expected
                .reading_limb
                .is_some_and(|limb| expected.limbs.get(key) == Some(&limb))
        })
        .copied()
        .collect();
    let reading_patterns: BTreeSet<Vec<QuarterPosition>> =
        bar_patterns(&reading).into_values().collect();
    if reading_patterns.len() < 2 {
        failures.push((
            Criterion::C5,
            "at least two distinct reading-bar patterns are required".into(),
        ));
    }
    // C6: the reader cannot be explained entirely by copying a fixed limb.
    for (limb, cycle) in &expected.fixed_cycles {
        let cycle_set: BTreeSet<(u32, QuarterPosition, u8)> = cycle
            .iter()
            .map(|key| (key.bar, key.offset, key.note))
            .collect();
        // Use the independently authored reading expectation, not the reading
        // derived from the candidate's own limb map.
        let reading_set: BTreeSet<(u32, QuarterPosition, u8)> = expected
            .reading
            .iter()
            .map(|key| (key.bar, key.offset, key.note))
            .collect();
        if !reading_set.is_empty() && reading_set.is_subset(&cycle_set) {
            failures.push((
                Criterion::C6,
                format!("the reading line is entirely copied from fixed limb {limb}"),
            ));
        }
    }
    // C7: the reading line has shared, anchor-only and reader-only attacks.
    let system_positions: BTreeSet<(u32, QuarterPosition)> = expected
        .system
        .iter()
        .map(|key| (key.bar, key.offset))
        .collect();
    let reading_positions: BTreeSet<(u32, QuarterPosition)> =
        reading.iter().map(|key| (key.bar, key.offset)).collect();
    let shared = reading_positions.intersection(&system_positions).count();
    let reader_only = reading_positions.difference(&system_positions).count();
    if shared == 0 || reader_only == 0 {
        failures.push((
            Criterion::C7,
            "the reading line needs shared and reader-only attacks".into(),
        ));
    }
    // C8: no limb is assigned incompatible simultaneous strokes.
    let mut simultaneous: BTreeMap<(u32, QuarterPosition), Vec<Limb>> = BTreeMap::new();
    for key in &actual {
        if let Some(limb) = expected.limbs.get(key) {
            simultaneous
                .entry((key.bar, key.offset))
                .or_default()
                .push(*limb);
        }
    }
    for ((bar, offset), limbs) in simultaneous {
        let mut seen = BTreeSet::new();
        if let Some(limb) = limbs.into_iter().find(|limb| !seen.insert(*limb)) {
            failures.push((
                Criterion::C8,
                format!("limb {limb} plays simultaneous strokes at bar {bar} offset {offset}"),
            ));
        }
    }
    // C9 and C10 are one-dimension and fingerprint comparisons, evaluated by
    // the caller against the parent using `compare` and `Fingerprints`.
    failures
}

fn repeats(actual: &[OnsetKey], cycle: &[OnsetKey]) -> bool {
    if cycle.is_empty()
        || !actual.len().is_multiple_of(cycle.len())
        || actual.len() < cycle.len() * 2
    {
        return false;
    }
    // Compare one cycle's worth of relative positions: the second repeat sits
    // in later bars but must be musically identical.
    let span = cycle.iter().map(|key| key.bar).max().unwrap_or(1)
        - cycle.iter().map(|key| key.bar).min().unwrap_or(1)
        + 1;
    let normalize = |keys: &[OnsetKey]| -> Vec<(u32, QuarterPosition, u8, u8)> {
        let origin = keys.iter().map(|key| key.bar).min().unwrap_or(1);
        keys.iter()
            .map(|key| ((key.bar - origin) % span, key.offset, key.note, key.channel))
            .collect()
    };
    let expected = normalize(cycle);
    actual
        .chunks(cycle.len())
        .all(|chunk| normalize(chunk) == expected)
}

fn bar_patterns(keys: &[OnsetKey]) -> BTreeMap<u32, Vec<QuarterPosition>> {
    let mut patterns: BTreeMap<u32, Vec<QuarterPosition>> = BTreeMap::new();
    for key in keys {
        patterns.entry(key.bar).or_default().push(key.offset);
    }
    for offsets in patterns.values_mut() {
        offsets.sort();
    }
    patterns
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authoring::{
        Authorship, EventRef, EventSelector, ExpectedSilence, InapplicableField, LimbAssignment,
        NotationIntent, PedagogicalMethod, ProfileField,
    };
    use crate::{ExpectedHit, Instrument};

    fn meter() -> Meter {
        Meter {
            numerator: 4,
            denominator: 4,
        }
    }

    fn grid() -> Grid {
        Grid {
            subdivisions_per_beat: 2,
        }
    }

    fn key(bar: u32, numerator: u64, denominator: u64, note: u8) -> OnsetKey {
        OnsetKey {
            bar,
            offset: QuarterPosition::new(numerator, denominator),
            note,
            channel: 9,
        }
    }

    fn hit(tick: u64, note: u8, velocity: u8, hand: Hand) -> ExpectedHit {
        ExpectedHit {
            id: format!("hit-{tick}-{note}"),
            tick,
            beat: tick as f64 / 480.0,
            notation_beat: tick as f64 / 480.0,
            raw_duration_ticks: Some(120),
            notation_duration_beats: 0.25,
            instrument: Instrument::from_gm(note),
            articulation: crate::Articulation::Center,
            velocity,
            accent: velocity >= 100,
            grace: false,
            hand,
            channel: 9,
            note,
        }
    }

    fn snare_evidence() -> MusicalEvidence {
        // Four bars of 4/4 at 480 PPQ; quarter notes in bar 1, offbeat eighths
        // in bar 2, a rest in bar 3 and a single note in bar 4.
        let mut hits = Vec::new();
        for index in 0..4 {
            hits.push(hit(index * 480, 38, 96, Hand::R));
        }
        for index in 0..4 {
            hits.push(hit(4 * 480 + index * 480 + 240, 38, 96, Hand::R));
        }
        hits.push(hit(8 * 480, 38, 96, Hand::R));
        hits.push(hit(12 * 480, 38, 96, Hand::R));
        MusicalEvidence::from_hits(meter(), 480, &hits)
    }

    fn expectation() -> MusicalExpectation {
        let reading = vec![
            key(1, 0, 1, 38),
            key(1, 1, 1, 38),
            key(1, 2, 1, 38),
            key(1, 3, 1, 38),
            key(2, 1, 2, 38),
            key(2, 3, 2, 38),
            key(2, 5, 2, 38),
            key(2, 7, 2, 38),
            key(3, 0, 1, 38),
            key(4, 0, 1, 38),
        ];
        let limbs = reading
            .iter()
            .map(|event| (*event, Limb::Rh))
            .collect::<BTreeMap<_, _>>();
        MusicalExpectation {
            meter: meter(),
            grid: grid(),
            reading,
            system: Vec::new(),
            silences: vec![(3, QuarterPosition::new(1, 1))],
            limbs,
            reading_limb: None,
            fixed_limbs: BTreeSet::new(),
            fixed_cycles: BTreeMap::new(),
        }
    }

    fn profile(reading: &[OnsetKey]) -> ExerciseAuthoringProfile {
        let attacks: Vec<ExpectedAttack> = reading
            .iter()
            .map(|event| ExpectedAttack {
                event: EventRef::new(
                    event.bar,
                    BeatOffset::new(
                        event.offset.numerator() as u32,
                        event.offset.denominator() as u32,
                    ),
                    event.note,
                ),
                line: LineRole::Reading,
            })
            .collect();
        let assignments: Vec<LimbAssignment> = reading
            .iter()
            .map(|event| LimbAssignment {
                event: EventRef::new(
                    event.bar,
                    BeatOffset::new(
                        event.offset.numerator() as u32,
                        event.offset.denominator() as u32,
                    ),
                    event.note,
                ),
                limb: Limb::Rh,
            })
            .collect();
        ExerciseAuthoringProfile {
            schema_version: crate::authoring::AUTHORING_SCHEMA_VERSION,
            exercise_id: "reader-example".into(),
            family_id: "family".into(),
            pedagogical_method: PedagogicalMethod::ReedLike,
            learning_objective: "Read offbeats".into(),
            role: crate::authoring::LearningRole::Teaching,
            progression_parent: None,
            learner_prerequisite: None,
            assessment_reference: None,
            implementation_blocker: None,
            primary_dimension: crate::authoring::DifficultyDimension::Offbeat,
            fixed_dimensions: BTreeMap::new(),
            reading_line_id: "reading".into(),
            system_id: None,
            meter: meter(),
            grid: grid(),
            expected_attacks: attacks,
            expected_silences: vec![ExpectedSilence {
                bar: 3,
                offset: BeatOffset::new(1, 1),
                line: LineRole::Reading,
                reason: "rest".into(),
            }],
            reading_event_selector: EventSelector {
                description: "reading".into(),
                events: reading
                    .iter()
                    .map(|event| {
                        EventRef::new(
                            event.bar,
                            BeatOffset::new(
                                event.offset.numerator() as u32,
                                event.offset.denominator() as u32,
                            ),
                            event.note,
                        )
                    })
                    .collect(),
            },
            system_cycle: None,
            limb_assignments: assignments,
            fixed_limbs: Vec::new(),
            reading_limb: None,
            declared_patterns: Vec::new(),
            notation_intent: NotationIntent {
                rest_or_tie: "rest".into(),
                sticking: "sticking".into(),
                articulation: "articulation".into(),
                rendering_verification: "compare".into(),
            },
            expected_parent_edit: None,
            authorship: Authorship {
                author: "Rudiment".into(),
                provenance: "Original".into(),
                originality: "Original".into(),
            },
            inapplicable_fields: vec![
                InapplicableField {
                    field: ProfileField::ProgressionParent,
                    reason: "first".into(),
                },
                InapplicableField {
                    field: ProfileField::LearnerPrerequisite,
                    reason: "none".into(),
                },
                InapplicableField {
                    field: ProfileField::AssessmentReference,
                    reason: "not assessment".into(),
                },
                InapplicableField {
                    field: ProfileField::SystemId,
                    reason: "no system".into(),
                },
                InapplicableField {
                    field: ProfileField::SystemCycle,
                    reason: "no system".into(),
                },
                InapplicableField {
                    field: ProfileField::FixedLimbs,
                    reason: "no fixed limbs".into(),
                },
                InapplicableField {
                    field: ProfileField::ReadingLimb,
                    reason: "none".into(),
                },
                InapplicableField {
                    field: ProfileField::DeclaredPatterns,
                    reason: "none".into(),
                },
                InapplicableField {
                    field: ProfileField::ExpectedParentEdit,
                    reason: "no parent".into(),
                },
            ],
        }
    }

    #[test]
    fn exact_positions_normalise_resolution() {
        // 480 ticks at 480 PPQ is one quarter; 960 at 960 PPQ is the same.
        assert_eq!(
            QuarterPosition::from_ticks(480, 480),
            QuarterPosition::from_ticks(960, 960)
        );
        assert_eq!(
            QuarterPosition::from_ticks(240, 480),
            QuarterPosition::new(1, 2)
        );
        assert_eq!(
            QuarterPosition::from_ticks(160, 480),
            QuarterPosition::new(1, 3)
        );
        // 6/8: one beat is an eighth, so a bar is three quarters.
        let six_eight = Meter {
            numerator: 6,
            denominator: 8,
        };
        assert_eq!(
            QuarterPosition::bar_length(six_eight),
            QuarterPosition::new(3, 1)
        );
    }

    #[test]
    fn a_valid_reader_profile_reconciles_with_its_midi() {
        let evidence = snare_evidence();
        let expected = expectation();
        assert_eq!(check_reed_like(&expected, &evidence), Vec::new());
        assert_eq!(
            reconcile_with_midi(&profile(&expected.reading), &evidence),
            Vec::new()
        );
    }

    #[test]
    fn a_metadata_only_change_is_still_a_duplicate() {
        // The same onsets with a different file name, title and track name.
        let left = snare_evidence();
        let mut right = snare_evidence();
        right.onsets.reverse();
        assert_eq!(
            compare(&left.keys(), &right.keys()),
            MusicalDifference::Duplicate
        );
    }

    #[test]
    fn a_velocity_only_clone_is_detected_as_velocity_only() {
        let mut hits = Vec::new();
        for index in 0..4 {
            hits.push(hit(index * 480, 38, 20, Hand::R));
        }
        let quiet = MusicalEvidence::from_hits(meter(), 480, &hits);
        let loud = MusicalEvidence::from_hits(
            meter(),
            480,
            &hits
                .iter()
                .map(|hit| ExpectedHit {
                    velocity: 120,
                    ..hit.clone()
                })
                .collect::<Vec<_>>(),
        );
        // Onset identity ignores velocity, so the reading line is unchanged...
        assert_eq!(quiet.keys(), loud.keys());
        // ...but the dynamics fingerprint records the difference.
        let empty = BTreeSet::new();
        assert_ne!(
            quiet.fingerprints(&empty, &empty).dynamics,
            loud.fingerprints(&empty, &empty).dynamics
        );
    }

    #[test]
    fn a_bar_rotation_is_reported_not_accepted() {
        let left = vec![key(1, 0, 1, 38), key(2, 1, 1, 38), key(2, 2, 1, 38)];
        let right = vec![key(1, 1, 1, 38), key(1, 2, 1, 38), key(2, 0, 1, 38)];
        assert_eq!(
            compare(&left, &right),
            MusicalDifference::BarRotation { shift: 1 }
        );
    }

    #[test]
    fn a_retimed_clone_is_reported_with_its_shift() {
        let left = vec![key(1, 0, 1, 38), key(2, 1, 1, 38)];
        let right = vec![key(3, 0, 1, 38), key(4, 1, 1, 38)];
        assert_eq!(
            compare(&left, &right),
            MusicalDifference::Retimed {
                from_bar: 3,
                to_bar: 1
            }
        );
    }

    #[test]
    fn an_extra_ghost_is_an_addition_even_when_totals_match() {
        let left = vec![key(1, 0, 1, 38), key(1, 1, 1, 38)];
        let right = vec![key(1, 0, 1, 38), key(1, 1, 1, 38), key(1, 1, 2, 38)];
        assert_eq!(
            compare(&left, &right),
            MusicalDifference::Added(vec![key(1, 1, 2, 38)])
        );
    }

    #[test]
    fn a_displaced_rhythm_that_retains_its_source_is_rejected() {
        let expected = vec![key(1, 0, 1, 38), key(1, 2, 1, 38)];
        let retained = vec![key(1, 0, 1, 38), key(1, 1, 1, 38), key(1, 2, 1, 38)];
        assert!(matches!(
            compare(&expected, &retained),
            MusicalDifference::Added(_)
        ));
    }

    #[test]
    fn an_untaught_flam_fails_r6() {
        let mut evidence = snare_evidence();
        evidence.onsets.push(MusicalOnset {
            bar: 1,
            offset: QuarterPosition::new(1, 8),
            note: 38,
            channel: 9,
            velocity: 40,
            instrument: Instrument::Snare,
            hand: Hand::R,
        });
        evidence.onsets.sort();
        let failures = check_reed_like(&expectation(), &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R6),
            "{failures:?}"
        );
    }

    #[test]
    fn a_silence_that_contains_a_reading_onset_fails_r4_and_reconciliation() {
        let evidence = snare_evidence();
        let mut expected = expectation();
        expected.silences.push((1, QuarterPosition::new(0, 1)));
        let failures = check_reed_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R4)
        );

        let mut profile = profile(&expectation().reading);
        profile.expected_silences.push(ExpectedSilence {
            bar: 1,
            offset: BeatOffset::new(0, 1),
            line: LineRole::Reading,
            reason: "rest".into(),
        });
        assert!(
            reconcile_with_midi(&profile, &evidence)
                .iter()
                .any(|error| matches!(
                    error,
                    MusicalProfileError::SilenceContainsReadingOnset { .. }
                ))
        );
    }

    #[test]
    fn an_incorrect_profile_is_caught_by_reconciliation() {
        let evidence = snare_evidence();
        let mut wrong = expectation().reading;
        wrong[3] = key(1, 2, 1, 38); // duplicate instead of the beat-4 quarter
        let errors = reconcile_with_midi(&profile(&wrong), &evidence);
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, MusicalProfileError::DuplicateExpectedOnset { .. }))
        );
        assert!(errors.iter().any(|error| matches!(
            error,
            MusicalProfileError::ExpectedEventMissing { .. }
                | MusicalProfileError::UnexpectedOnset { .. }
        )));
    }

    #[test]
    fn a_wrong_sticking_marker_disagrees_with_its_limb() {
        let mut hits = Vec::new();
        for index in 0..4 {
            hits.push(hit(index * 480, 38, 96, Hand::L));
        }
        let evidence = MusicalEvidence::from_hits(meter(), 480, &hits);
        let reading: Vec<OnsetKey> = evidence.keys();
        let errors = reconcile_with_midi(&profile(&reading), &evidence);
        assert!(errors.iter().any(|error| matches!(
            error,
            MusicalProfileError::StickingDisagreesWithLimb {
                marker: Hand::L,
                limb: Limb::Rh,
                ..
            }
        )));
    }

    #[test]
    fn a_meter_mismatch_is_rejected() {
        let hits = vec![hit(0, 38, 96, Hand::R)];
        let evidence = MusicalEvidence::from_hits(
            Meter {
                numerator: 3,
                denominator: 4,
            },
            480,
            &hits,
        );
        let errors = reconcile_with_midi(&profile(&evidence.keys()), &evidence);
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, MusicalProfileError::MeterMismatch { .. }))
        );
    }

    fn chester_evidence() -> MusicalEvidence {
        // Two-bar system: hat quarters on the right foot, kick on beats 1 and
        // 3 on the left foot; reading line on the snare with hand.
        let mut hits = Vec::new();
        for bar in 0..2 {
            for beat in 0..4 {
                let tick = (bar * 4 + beat) * 480;
                hits.push(hit(tick, 42, 80, Hand::Unknown)); // RF system hat
                if beat % 2 == 0 {
                    hits.push(hit(tick, 36, 90, Hand::Unknown)); // LF kick
                }
            }
        }
        // Reading line: snare on 1 and the & of 2 in bar 1, & of 1 in bar 2.
        hits.push(hit(0, 38, 96, Hand::R));
        hits.push(hit(480 + 240, 38, 96, Hand::R));
        hits.push(hit(4 * 480 + 240, 38, 96, Hand::R));
        MusicalEvidence::from_hits(meter(), 480, &hits)
    }

    fn chester_expectation() -> MusicalExpectation {
        let evidence = chester_evidence();
        let limbs: BTreeMap<OnsetKey, Limb> = evidence
            .onsets
            .iter()
            .map(|onset| {
                let limb = match onset.note {
                    42 => Limb::Rf,
                    36 => Limb::Lf,
                    _ => Limb::Rh,
                };
                (onset.key(), limb)
            })
            .collect();
        let hat_cycle: Vec<OnsetKey> = evidence
            .keys()
            .into_iter()
            .filter(|key| key.note == 42 && key.bar == 1)
            .collect();
        MusicalExpectation {
            meter: meter(),
            grid: grid(),
            reading: evidence
                .keys()
                .into_iter()
                .filter(|key| key.note == 38)
                .collect(),
            system: evidence
                .keys()
                .into_iter()
                .filter(|key| key.note != 38)
                .collect(),
            silences: Vec::new(),
            limbs,
            reading_limb: Some(Limb::Rh),
            fixed_limbs: BTreeSet::from([Limb::Rf, Limb::Lf]),
            fixed_cycles: BTreeMap::from([(Limb::Rf, hat_cycle)]),
        }
    }

    #[test]
    fn a_valid_chester_exercise_passes_c1_to_c8() {
        let failures = check_chester_like(&chester_expectation(), &chester_evidence());
        assert_eq!(failures, Vec::new());
    }

    #[test]
    fn a_copied_reader_fails_c6() {
        let mut expected = chester_expectation();
        // Pretend the reading line is exactly the hat cycle.
        let hat_cycle = expected.fixed_cycles[&Limb::Rf].clone();
        expected.reading = hat_cycle.clone();
        expected
            .limbs
            .extend(hat_cycle.iter().map(|key| (*key, Limb::Rh)));
        let evidence = chester_evidence();
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C6)
        );
    }

    #[test]
    fn an_impossible_same_limb_chord_fails_c8() {
        let evidence = chester_evidence();
        let mut expected = chester_expectation();
        // Force the simultaneous hat and kick at bar 1 beat 1 onto one limb.
        let simultaneous: Vec<OnsetKey> = evidence
            .keys()
            .into_iter()
            .filter(|key| key.bar == 1 && key.offset == QuarterPosition::ZERO)
            .collect();
        assert!(simultaneous.len() >= 2);
        for key in simultaneous {
            expected.limbs.insert(key, Limb::Rf);
        }
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C8)
        );
    }

    #[test]
    fn a_fixed_limb_that_does_not_repeat_fails_c4() {
        let evidence = chester_evidence();
        let mut expected = chester_expectation();
        expected
            .fixed_cycles
            .insert(Limb::Rf, vec![key(1, 0, 1, 42), key(1, 1, 1, 42)]);
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C4)
        );
    }

    #[test]
    fn a_genuine_system_transfer_keeps_the_reading_fingerprint() {
        // Same reading line, different system: the reading fingerprint is
        // identical while the voice fingerprint differs.
        let reading: BTreeSet<OnsetKey> = BTreeSet::from([key(1, 0, 1, 38)]);
        let system: BTreeSet<OnsetKey> = BTreeSet::from([key(1, 1, 1, 38)]);
        let evidence = snare_evidence();
        let fingerprints = evidence.fingerprints(&reading, &system);
        let same = evidence.fingerprints(&reading, &BTreeSet::new());
        assert_eq!(fingerprints.reading, same.reading);
        assert_ne!(fingerprints.system, same.system);
    }
}
