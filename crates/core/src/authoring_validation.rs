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

    /// Whether this position falls on the grid. `Grid` counts subdivisions of
    /// a *meter beat*, not of a quarter note: in 6/8 one beat is an eighth and
    /// in 2/2 it is a half note. A position is on the grid when it is a whole
    /// number of `1 / (subdivisions * meter_denominator / 4)` units.
    pub fn is_on_grid(self, grid: Grid, meter: Meter) -> bool {
        let scaled = u128::from(self.numerator)
            * u128::from(grid.subdivisions_per_beat)
            * u128::from(meter.denominator);
        scaled % (u128::from(self.denominator) * 4) == 0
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
    /// The notated articulation (rim, open hat, wires off, ...). It is not part
    /// of the onset identity, but a changed articulation is a real musical
    /// change that a dynamics view must still show.
    pub articulation: crate::Articulation,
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
    /// Tempo when the evidence came from a parsed exercise. Tempo is not part
    /// of the onset identity, but it is a musical property of the material, so
    /// the structure view records it.
    pub tempo_bpm: Option<f64>,
    pub onsets: Vec<MusicalOnset>,
}

impl MusicalEvidence {
    /// Reconstruct exact onsets from a parsed exercise.
    ///
    /// `Exercise::hits` already contains only positive-velocity Note Ons, in
    /// tick order. We re-place each hit by exact bar arithmetic; the parser's
    /// floating-point beat is never used for comparison.
    pub fn from_exercise(exercise: &Exercise) -> Self {
        let mut evidence = Self::from_hits(
            Meter {
                numerator: exercise.meter_numerator,
                denominator: exercise.meter_denominator,
            },
            exercise.ticks_per_beat,
            &exercise.hits,
        );
        evidence.tempo_bpm = Some(exercise.tempo_bpm);
        evidence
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
                articulation: hit.articulation,
            });
        }
        onsets.sort();
        Self {
            meter,
            tempo_bpm: None,
            onsets,
        }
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
        self.fingerprints_with_context(reading, system, &[], None, None)
    }

    /// Fingerprints that also preserve profile-resolved limbs, declared
    /// silences and the declared cycle length. MIDI alone can only distinguish
    /// `R`/`L`/`F`; the explicit limb map is what keeps right and left foot
    /// apart.
    pub fn fingerprints_with_context(
        &self,
        reading: &BTreeSet<OnsetKey>,
        system: &BTreeSet<OnsetKey>,
        silences: &[(u32, QuarterPosition)],
        cycle_bars: Option<u32>,
        limbs: Option<&BTreeMap<OnsetKey, Limb>>,
    ) -> Fingerprints {
        FingerprintSet::from_evidence(self, reading, system, silences, cycle_bars, limbs).finish()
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
    pub silence: String,
    pub cycle: String,
}

#[derive(Default)]
struct FingerprintSet {
    reading: Vec<String>,
    system: Vec<String>,
    voice: Vec<String>,
    limb: Vec<String>,
    dynamics: Vec<String>,
    structure: Vec<String>,
    silence: Vec<String>,
    cycle: Vec<String>,
}

impl FingerprintSet {
    fn from_evidence(
        evidence: &MusicalEvidence,
        reading: &BTreeSet<OnsetKey>,
        system: &BTreeSet<OnsetKey>,
        silences: &[(u32, QuarterPosition)],
        cycle_bars: Option<u32>,
        limbs: Option<&BTreeMap<OnsetKey, Limb>>,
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
            let limb = limbs
                .and_then(|map| map.get(&key).copied())
                .map(|limb| limb.to_string())
                .unwrap_or_else(|| format!("{:?}", onset.hand));
            set.limb.push(format!("{position}:{limb}"));
            // Velocity is bucketed into authored dynamic layers rather than
            // kept raw: a uniform offset is not a new dynamic objective. The
            // articulation is included because a rim instead of a centre is a
            // real change even at the same velocity.
            set.dynamics.push(format!(
                "{position}:{}:{}:{:?}",
                onset.note,
                dynamic_layer(onset.velocity),
                onset.articulation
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
        if let Some(tempo) = evidence.tempo_bpm {
            set.structure.push(format!("tempo:{tempo:.3}"));
        }
        set.silence = silences
            .iter()
            .map(|(bar, offset)| format!("{bar}@{offset}"))
            .collect();
        if let Some(bars) = cycle_bars {
            set.cycle.push(format!("cycle:{bars}"));
        }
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
            silence: digest(&self.silence),
            cycle: digest(&self.cycle),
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
    /// A reviewed, declared move from one musical role to another.
    DeclaredTransfer {
        transfers: Vec<(OnsetKey, OnsetKey)>,
    },
    /// Different events, no simple relationship.
    Different,
}

/// A reviewer-visible declaration that one event legitimately moved from a
/// source role to a destination role. The roles must actually differ and the
/// two events must occupy the same rhythmic position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferDeclaration {
    pub from: OnsetKey,
    pub to: OnsetKey,
    pub from_role: LineRole,
    pub to_role: LineRole,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferError {
    RolesNotChanged,
    PositionChanged,
    UndeclaredChange,
    DeclaredTransferDidNotOccur,
}

/// Compare two onset sets while allowing only explicitly declared transfers.
/// A declaration is not trusted by itself: the roles must differ, the position
/// must be unchanged, and the actual removed/added sets must be exactly the
/// declared pairs.
pub fn compare_with_transfers(
    left: &[OnsetKey],
    right: &[OnsetKey],
    declarations: &[TransferDeclaration],
) -> Result<MusicalDifference, TransferError> {
    let mut a = left.to_vec();
    let mut b = right.to_vec();
    a.sort();
    b.sort();
    let counts_a = onset_counts(&a);
    let counts_b = onset_counts(&b);
    let removed = multiset_difference(&counts_a, &counts_b);
    let added = multiset_difference(&counts_b, &counts_a);

    let mut declared_from: BTreeMap<OnsetKey, usize> = BTreeMap::new();
    let mut declared_to: BTreeMap<OnsetKey, usize> = BTreeMap::new();
    for declaration in declarations {
        if declaration.from_role == declaration.to_role {
            return Err(TransferError::RolesNotChanged);
        }
        if declaration.from.bar != declaration.to.bar
            || declaration.from.offset != declaration.to.offset
        {
            return Err(TransferError::PositionChanged);
        }
        *declared_from.entry(declaration.from).or_insert(0) += 1;
        *declared_to.entry(declaration.to).or_insert(0) += 1;
    }
    if declared_from != onset_counts(&removed) || declared_to != onset_counts(&added) {
        if removed.is_empty() && added.is_empty() {
            return Err(TransferError::DeclaredTransferDidNotOccur);
        }
        return Err(TransferError::UndeclaredChange);
    }
    if declarations.is_empty() {
        return Ok(compare(left, right));
    }
    Ok(MusicalDifference::DeclaredTransfer {
        transfers: declarations
            .iter()
            .map(|declaration| (declaration.from, declaration.to))
            .collect(),
    })
}

/// One catalogue inventory compared with its merge base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryDelta {
    pub unchanged: BTreeSet<String>,
    pub added: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryError {
    /// A base entry disappeared. A replacement is still a removal, so it can
    /// never silently offset an addition.
    Removed(Vec<String>),
    /// The current catalogue added IDs the ticket did not declare.
    UnexpectedAddition(Vec<String>),
    /// The ticket declared IDs that are not present in the current catalogue.
    MissingAddition(Vec<String>),
}

/// Reconcile a ticket's inventory against its merge base by exact stable ID.
/// This is deliberately an ID-set operation, not a count comparison: deleting
/// or replacing an old asset cannot cancel out a new one.
pub fn reconcile_inventory(
    base: &BTreeSet<String>,
    current: &BTreeSet<String>,
    expected_additions: &BTreeSet<String>,
) -> Result<InventoryDelta, Vec<InventoryError>> {
    let removed: Vec<String> = base.difference(current).cloned().collect();
    let added: BTreeSet<String> = current.difference(base).cloned().collect();
    let unexpected: Vec<String> = added.difference(expected_additions).cloned().collect();
    let missing: Vec<String> = expected_additions.difference(&added).cloned().collect();
    let mut errors = Vec::new();
    if !removed.is_empty() {
        errors.push(InventoryError::Removed(removed));
    }
    if !unexpected.is_empty() {
        errors.push(InventoryError::UnexpectedAddition(unexpected));
    }
    if !missing.is_empty() {
        errors.push(InventoryError::MissingAddition(missing));
    }
    if errors.is_empty() {
        Ok(InventoryDelta {
            unchanged: base.intersection(current).cloned().collect(),
            added,
        })
    } else {
        Err(errors)
    }
}

/// A near-match report: the musical relationship plus every dynamic change.
/// A reviewer sees *why* two exercises resemble each other instead of a bare
/// similarity score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NearMatch {
    pub difference: MusicalDifference,
    pub velocity_changes: Vec<(OnsetKey, u8, u8)>,
    pub shared_onsets: usize,
}

/// Every velocity for each onset identity, sorted so duplicate strokes keep
/// their multiplicity instead of collapsing into one map entry.
fn velocities_by_key(onsets: &[MusicalOnset]) -> BTreeMap<OnsetKey, Vec<u8>> {
    let mut velocities: BTreeMap<OnsetKey, Vec<u8>> = BTreeMap::new();
    for onset in onsets {
        velocities
            .entry(onset.key())
            .or_default()
            .push(onset.velocity);
    }
    for values in velocities.values_mut() {
        values.sort();
    }
    velocities
}

pub fn near_match(left: &[MusicalOnset], right: &[MusicalOnset]) -> NearMatch {
    let left_keys: Vec<OnsetKey> = left.iter().map(MusicalOnset::key).collect();
    let right_keys: Vec<OnsetKey> = right.iter().map(MusicalOnset::key).collect();
    let counts_left = onset_counts(&left_keys);
    let counts_right = onset_counts(&right_keys);
    let shared_onsets = counts_left
        .iter()
        .map(|(key, count)| count.min(counts_right.get(key).unwrap_or(&0)))
        .sum();
    let left_velocity = velocities_by_key(left);
    let right_velocity = velocities_by_key(right);
    let difference = if left_keys == right_keys {
        if left_velocity == right_velocity {
            MusicalDifference::Duplicate
        } else {
            MusicalDifference::VelocityOnly
        }
    } else {
        compare(&left_keys, &right_keys)
    };
    // Pair the sorted velocities of each identity occurrence by occurrence so
    // a changed second stroke is reported even when the first is unchanged.
    let mut velocity_changes = Vec::new();
    for (key, left_values) in &left_velocity {
        let Some(right_values) = right_velocity.get(key) else {
            continue;
        };
        for (left, right) in left_values.iter().zip(right_values.iter()) {
            if left != right {
                velocity_changes.push((*key, *left, *right));
            }
        }
    }
    NearMatch {
        difference,
        velocity_changes,
        shared_onsets,
    }
}

/// An instrument-independent, ordered reading fingerprint.
///
/// It is the reading line's sounding positions as `(bar, offset)` pairs in
/// time order, deduplicated. Note, channel, velocity, articulation and limb are
/// deliberately excluded: the same reading line can be transferred to another
/// sound source or limb while remaining the same reading demand. This is the
/// fingerprint published for the pathway-transfer work in #571 and #573.
///
/// It is strictly more specific than an attack count: a line with the same
/// number of attacks but a silent position on the wrong beat produces a
/// different fingerprint.
pub fn ordered_reading_fingerprint(
    evidence: &MusicalEvidence,
    reading: &BTreeSet<OnsetKey>,
) -> Vec<(u32, QuarterPosition)> {
    let mut positions: Vec<(u32, QuarterPosition)> = evidence
        .onsets
        .iter()
        .filter(|onset| reading.contains(&onset.key()))
        .map(|onset| (onset.bar, onset.offset))
        .collect();
    positions.sort();
    positions.dedup();
    positions
}

/// The shortest number of bars after which the onset pattern repeats. The
/// pattern must repeat at least twice, so a single cycle reports nothing.
pub fn shortest_bar_period(keys: &[OnsetKey]) -> Option<u32> {
    let min = keys.iter().map(|key| key.bar).min()?;
    let max = keys.iter().map(|key| key.bar).max()?;
    let span = max - min + 1;
    let set: BTreeSet<OnsetKey> = keys.iter().copied().collect();
    (1..=span / 2).find(|period| {
        let first_cycle_populated = set.iter().any(|key| key.bar < min + period);
        first_cycle_populated
            && set.iter().all(|key| {
                let shifted_bar = key.bar + period;
                shifted_bar > max
                    || set.contains(&OnsetKey {
                        bar: shifted_bar,
                        ..*key
                    })
            })
    })
}

/// Count each onset occurrence, preserving multiplicity.
fn onset_counts(keys: &[OnsetKey]) -> BTreeMap<OnsetKey, usize> {
    let mut counts = BTreeMap::new();
    for key in keys {
        *counts.entry(*key).or_insert(0) += 1;
    }
    counts
}

/// The entries of `left` that are not matched by `right`, with multiplicity.
/// `[X, X]` minus `[X]` is `[X]`, not nothing.
fn multiset_difference(
    left: &BTreeMap<OnsetKey, usize>,
    right: &BTreeMap<OnsetKey, usize>,
) -> Vec<OnsetKey> {
    let mut difference = Vec::new();
    for (key, count) in left {
        let matched = right.get(key).copied().unwrap_or(0);
        for _ in 0..count.saturating_sub(matched) {
            difference.push(*key);
        }
    }
    difference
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
    let counts_a = onset_counts(&a);
    let counts_b = onset_counts(&b);
    let added: Vec<OnsetKey> = multiset_difference(&counts_b, &counts_a);
    let removed: Vec<OnsetKey> = multiset_difference(&counts_a, &counts_b);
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
    FootInstrumentNeedsFootLimb {
        event: String,
        limb: Limb,
    },
    FootLimbOnHandInstrument {
        event: String,
        limb: Limb,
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
            Self::FootInstrumentNeedsFootLimb { event, limb } => write!(
                formatter,
                "{event}: foot instrument assigned hand limb {limb}"
            ),
            Self::FootLimbOnHandInstrument { event, limb } => write!(
                formatter,
                "{event}: hand instrument assigned foot limb {limb}"
            ),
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
        let foot_instrument = is_foot_instrument(onset);
        match (onset.hand, limb) {
            (Hand::R, assigned) if !matches!(assigned, Limb::Rh) => {
                errors.push(MusicalProfileError::StickingDisagreesWithLimb {
                    event: key.to_string(),
                    marker: Hand::R,
                    limb: *assigned,
                });
            }
            (Hand::L, assigned) if !matches!(assigned, Limb::Lh) => {
                errors.push(MusicalProfileError::StickingDisagreesWithLimb {
                    event: key.to_string(),
                    marker: Hand::L,
                    limb: *assigned,
                });
            }
            // A bare `F` marker is fine once the profile resolves it to a foot
            // limb - but only for material that is actually played by a foot.
            (Hand::Unknown, assigned @ (Limb::Rf | Limb::Lf)) if foot_instrument => {
                let _ = assigned;
            }
            (Hand::Unknown, assigned @ (Limb::Rf | Limb::Lf)) => {
                errors.push(MusicalProfileError::FootLimbOnHandInstrument {
                    event: key.to_string(),
                    limb: *assigned,
                });
            }
            // Conversely, a foot instrument cannot be played by a hand.
            (_, assigned @ (Limb::Rh | Limb::Lh)) if foot_instrument => {
                errors.push(MusicalProfileError::FootInstrumentNeedsFootLimb {
                    event: key.to_string(),
                    limb: *assigned,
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
        let keys: Vec<OnsetKey> = profile
            .limb_assignments
            .iter()
            .filter(|assignment| assignment.limb == pattern.limb)
            .map(|assignment| profile_key(&assignment.event, profile.meter))
            .collect();
        let span = keys
            .iter()
            .map(|key| key.bar)
            .max()
            .unwrap_or(0)
            .saturating_sub(keys.iter().map(|key| key.bar).min().unwrap_or(0))
            + 1;
        let expected_span = pattern.bars.saturating_mul(pattern.repeats.max(1));
        if !keys.is_empty()
            && (span != expected_span || !pattern_repeats(&keys, pattern.bars, pattern.repeats))
        {
            errors.push(MusicalProfileError::CycleDoesNotRepeat {
                limb: pattern.limb,
                expected_bars: expected_span,
                actual_bars: span,
            });
        }
    }

    errors
}

/// Whether this onset is physically played by a foot: kick, pedal hi-hat, or a
/// pedal-articulated hat. A hand limb on one of these is a contradiction.
fn is_foot_instrument(onset: &MusicalOnset) -> bool {
    matches!(onset.instrument, Instrument::Kick | Instrument::PedalHat)
        || onset.articulation == crate::Articulation::Pedal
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
    /// Independently authored dynamic layer (0 ghost, 1 ordinary, 2 accent,
    /// 3 strong accent) per onset. Empty means dynamics are not asserted.
    pub dynamics: BTreeMap<OnsetKey, u8>,
    /// Whether the reading line moves between pulses. C7 only demands a
    /// reader-only attack once it does; at entry level shared and anchor-only
    /// attacks are enough.
    pub reading_moves_between_pulses: bool,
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
        if !key.offset.is_on_grid(expected.grid, expected.meter) {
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
    // Project the reading line from the evidence independently of the brief
    // (by its instrument, and by its reading limb when one is designated), so
    // an *extra* reading onset cannot hide inside the expected set.
    let reading_notes: BTreeSet<u8> = expected_reading.iter().map(|key| key.note).collect();
    let actual_reading: BTreeSet<OnsetKey> = actual
        .iter()
        .filter(|key| reading_notes.contains(&key.note))
        .filter(|key| match expected.reading_limb {
            Some(limb) => expected.limbs.get(key) == Some(&limb),
            None => true,
        })
        .copied()
        .collect();
    if actual_reading != expected_reading {
        let extra: Vec<String> = actual_reading
            .difference(&expected_reading)
            .map(ToString::to_string)
            .collect();
        let missing: Vec<String> = expected_reading
            .difference(&actual_reading)
            .map(ToString::to_string)
            .collect();
        failures.push((
            Criterion::R5,
            format!(
                "the reading onsets do not match the brief exactly (extra: {extra:?}, missing: {missing:?})"
            ),
        ));
    }
    // R6: no untaught flams, drags, rolls or dynamics. A second stroke of the
    // same note close to a reading onset is a flam/drag the brief did not
    // declare; a run of three or more is a roll. Dynamic layers must match the
    // independently authored expectation.
    let mut stroke_run = 1usize;
    for window in evidence.onsets.windows(2) {
        let (first, second) = (&window[0], &window[1]);
        let close = first.note == second.note
            && first.bar == second.bar
            && second.offset.checked_sub(first.offset).is_some_and(|gap| {
                gap < QuarterPosition::new(1, 4) && gap != QuarterPosition::ZERO
            });
        if close {
            stroke_run += 1;
            if stroke_run >= 3 {
                failures.push((
                    Criterion::R6,
                    format!(
                        "untaught roll at bar {} offset {}",
                        first.bar, second.offset
                    ),
                ));
            } else {
                failures.push((
                    Criterion::R6,
                    format!(
                        "untaught flam or drag at bar {} offset {}",
                        first.bar, second.offset
                    ),
                ));
            }
        } else {
            stroke_run = 1;
        }
    }
    for onset in &evidence.onsets {
        if let Some(expected_layer) = expected.dynamics.get(&onset.key()) {
            let actual_layer = dynamic_layer(onset.velocity);
            if actual_layer != *expected_layer {
                failures.push((
                    Criterion::R6,
                    format!(
                        "untaught dynamic layer {actual_layer} (expected {expected_layer}) at bar {} offset {}",
                        onset.bar, onset.offset
                    ),
                ));
            }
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
    // C4: each fixed limb repeats its complete cycle, and the declared cycle
    // is the shortest period rather than a multiple of it.
    for (limb, cycle) in &expected.fixed_cycles {
        let actual_cycle: Vec<OnsetKey> = actual
            .iter()
            .filter(|key| expected.limbs.get(key) == Some(limb))
            .copied()
            .collect();
        let cycle_span = cycle
            .iter()
            .map(|key| key.bar)
            .max()
            .unwrap_or(0)
            .saturating_sub(cycle.iter().map(|key| key.bar).min().unwrap_or(0))
            + 1;
        if cycle.is_empty()
            || !repeats(&actual_cycle, cycle)
            || shortest_bar_period(&actual_cycle) != Some(cycle_span)
        {
            failures.push((
                Criterion::C4,
                format!("fixed limb {limb} does not repeat its complete shortest cycle"),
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
    let anchor_only = system_positions.difference(&reading_positions).count();
    let reader_only = reading_positions.difference(&system_positions).count();
    let reading_bars: BTreeSet<u32> = reading.iter().map(|key| key.bar).collect();
    let system_bars: BTreeSet<u32> = expected.system.iter().map(|key| key.bar).collect();
    // Entry-level reading may stay on the system's pulses: shared and
    // anchor-only attacks are mandatory there. Reader-only attacks become
    // mandatory once the reading line moves between pulses.
    if shared == 0
        || anchor_only == 0
        || (expected.reading_moves_between_pulses && reader_only == 0)
    {
        failures.push((
            Criterion::C7,
            format!(
                "the reading line needs shared and anchor-only attacks (shared {shared}, anchor-only {anchor_only}){}",
                if expected.reading_moves_between_pulses {
                    format!(" and reader-only attacks once it moves between pulses (reader-only {reader_only})")
                } else {
                    String::new()
                }
            ),
        ));
    }
    if !reading_bars.is_subset(&system_bars) {
        failures.push((
            Criterion::C7,
            "a reading bar has no same-bar groove/system context".into(),
        ));
    }
    // A ghost or ornament must sit inside a bar that carries groove or reading
    // context. Onsets in a padding bar are not part of the exercise, however
    // quietly they are played.
    let onset_bars: BTreeSet<u32> = actual.iter().map(|key| key.bar).collect();
    let context_bars: BTreeSet<u32> = system_bars.union(&reading_bars).copied().collect();
    let outside: Vec<u32> = onset_bars.difference(&context_bars).copied().collect();
    if !outside.is_empty() {
        failures.push((
            Criterion::C7,
            format!("onsets outside groove bars: {outside:?}"),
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

/// R8: the child changes exactly the declared parent objective, and nothing
/// outside it. `allowed_change` contains the events the parent edit may add or
/// remove; all other events must be invariant.
pub fn check_r8_parent_objective(
    child: &[OnsetKey],
    parent: &[OnsetKey],
    allowed_change: &BTreeSet<OnsetKey>,
) -> Vec<(Criterion, String)> {
    let child: BTreeSet<OnsetKey> = child.iter().copied().collect();
    let parent: BTreeSet<OnsetKey> = parent.iter().copied().collect();
    let changes: BTreeSet<OnsetKey> = child.symmetric_difference(&parent).copied().collect();
    let mut failures = Vec::new();
    if changes.is_empty() {
        failures.push((
            Criterion::R8,
            "the exercise adds no new objective over its parent".into(),
        ));
    }
    let undeclared: Vec<OnsetKey> = changes.difference(allowed_change).copied().collect();
    if !undeclared.is_empty() {
        failures.push((
            Criterion::R8,
            format!(
                "the exercise changes {} event(s) outside the declared parent edit: {}",
                undeclared.len(),
                undeclared
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    failures
}

/// C9: a system change and a reading change are separate dimensions. Exactly
/// one of the two may change relative to the parent.
pub fn check_c9_separate_changes(
    child_reading: &[OnsetKey],
    child_system: &[OnsetKey],
    parent_reading: &[OnsetKey],
    parent_system: &[OnsetKey],
) -> Vec<(Criterion, String)> {
    let reading_changed = child_reading.iter().copied().collect::<BTreeSet<_>>()
        != parent_reading.iter().copied().collect::<BTreeSet<_>>();
    let system_changed = child_system.iter().copied().collect::<BTreeSet<_>>()
        != parent_system.iter().copied().collect::<BTreeSet<_>>();
    if reading_changed == system_changed {
        vec![(
            Criterion::C9,
            "exactly one of the reading line and the system must change".into(),
        )]
    } else {
        Vec::new()
    }
}

/// C10: fingerprints are independent views. Equal reading/system views mean
/// the comparison cannot distinguish a transfer from a copy.
pub fn check_c10_independent_fingerprints(fingerprints: &Fingerprints) -> Vec<(Criterion, String)> {
    let mut failures = Vec::new();
    if fingerprints.reading == fingerprints.system {
        failures.push((
            Criterion::C10,
            "reading and system fingerprints are identical".into(),
        ));
    }
    if fingerprints.voice == fingerprints.limb {
        failures.push((
            Criterion::C10,
            "voice and limb fingerprints are identical".into(),
        ));
    }
    if fingerprints.structure == fingerprints.dynamics {
        failures.push((
            Criterion::C10,
            "structure and dynamics fingerprints are identical".into(),
        ));
    }
    failures
}

fn pattern_repeats(actual: &[OnsetKey], cycle_bars: u32, repeats: u32) -> bool {
    if cycle_bars == 0 || repeats < 2 || actual.is_empty() {
        return false;
    }
    let origin = actual.iter().map(|key| key.bar).min().unwrap_or(1);
    let expected_span = cycle_bars.saturating_mul(repeats);
    if actual
        .iter()
        .map(|key| key.bar)
        .max()
        .unwrap_or(origin)
        .saturating_sub(origin)
        + 1
        != expected_span
    {
        return false;
    }
    let first_cycle: BTreeSet<(u32, QuarterPosition, u8, u8)> = actual
        .iter()
        .filter(|key| key.bar < origin + cycle_bars)
        .map(|key| (key.bar - origin, key.offset, key.note, key.channel))
        .collect();
    actual.iter().all(|key| {
        first_cycle.contains(&(
            (key.bar - origin) % cycle_bars,
            key.offset,
            key.note,
            key.channel,
        ))
    })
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
        Authorship, EventRef, EventSelector, ExpectedSilence, InapplicableField,
        LEGACY_PROFILE_EXEMPT_IDS, LearningRole, LimbAssignment, NotationIntent, PedagogicalMethod,
        ProfileField, SequenceKind, validate_sequence,
    };
    use crate::{Articulation, ExpectedHit, Instrument, TempoChange};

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
        // The brief is one ordinary/accented snare line, authored here rather
        // than read back from the MIDI fixture.
        let dynamics = reading.iter().map(|event| (*event, 2)).collect();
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
            dynamics,
            reading_moves_between_pulses: false,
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
    fn grid_subdivisions_follow_the_meter_beat() {
        let six_eight = Meter {
            numerator: 6,
            denominator: 8,
        };
        let two_two = Meter {
            numerator: 2,
            denominator: 2,
        };
        let two_per_beat = Grid {
            subdivisions_per_beat: 2,
        };
        // 6/8: the beat is an eighth, so two subdivisions per beat is a
        // sixteenth grid. An eighth (1/2 quarter) and a sixteenth (1/4) are on
        // it; a triplet eighth (1/3) is not.
        assert!(QuarterPosition::new(1, 2).is_on_grid(two_per_beat, six_eight));
        assert!(QuarterPosition::new(1, 4).is_on_grid(two_per_beat, six_eight));
        assert!(!QuarterPosition::new(1, 3).is_on_grid(two_per_beat, six_eight));
        // 2/2: the beat is a half note, so two subdivisions per beat is a
        // quarter grid. A quarter is on it; an eighth is not.
        assert!(QuarterPosition::new(1, 1).is_on_grid(two_per_beat, two_two));
        assert!(!QuarterPosition::new(1, 2).is_on_grid(two_per_beat, two_two));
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
    fn reordered_onsets_are_still_a_duplicate() {
        // Onset order is not musical identity. File metadata and encoding are
        // covered separately by `a_renamed_reencoded_clone_is_still_a_duplicate`,
        // which builds real exercises with different IDs, titles, track names
        // and PPQ resolutions.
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
    fn duplicate_multiplicity_is_compared_as_a_multiset() {
        let x = key(1, 0, 1, 38);
        let y = key(1, 1, 1, 38);
        // [X, X] vs [X, Y]: the removed X cannot hide behind the shared X.
        assert_eq!(
            compare(&[x, x], &[x, y]),
            MusicalDifference::Different,
            "one X was removed even though another X remains"
        );
        // [X] vs [X, X]: a duplicated stroke is an addition, not "Different".
        assert_eq!(compare(&[x], &[x, x]), MusicalDifference::Added(vec![x]));
        assert_eq!(compare(&[x, x], &[x]), MusicalDifference::Removed(vec![x]));
        // A declaration must account for the actual multiplicity too. A
        // transfer keeps the rhythmic position and changes only the role.
        let moved = key(1, 0, 1, 42);
        let transfer = TransferDeclaration {
            from: x,
            to: moved,
            from_role: LineRole::Reading,
            to_role: LineRole::System,
        };
        assert_eq!(
            compare_with_transfers(&[x, x], &[x, moved], &[transfer]),
            Ok(MusicalDifference::DeclaredTransfer {
                transfers: vec![(x, moved)]
            })
        );
        assert_eq!(
            compare_with_transfers(&[x, x], &[x, moved], &[]),
            Err(TransferError::UndeclaredChange)
        );
    }

    #[test]
    fn near_match_reports_velocity_changes_for_duplicate_onsets() {
        let key = onset_key(0, 38);
        let quiet = vec![onset(key, 20), onset(key, 20)];
        let mixed = vec![onset(key, 20), onset(key, 110)];
        let report = near_match(&quiet, &mixed);
        assert_eq!(report.difference, MusicalDifference::VelocityOnly);
        assert_eq!(report.shared_onsets, 2);
        assert_eq!(report.velocity_changes, vec![(key, 20, 110)]);
    }

    fn onset_key(tick: u64, note: u8) -> OnsetKey {
        OnsetKey {
            bar: 1,
            offset: QuarterPosition::from_ticks(tick, 480),
            note,
            channel: 9,
        }
    }

    fn onset(key: OnsetKey, velocity: u8) -> MusicalOnset {
        MusicalOnset {
            bar: key.bar,
            offset: key.offset,
            note: key.note,
            channel: key.channel,
            velocity,
            instrument: Instrument::from_gm(key.note),
            hand: Hand::R,
            articulation: Articulation::Center,
        }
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
    fn an_extra_reading_onset_fails_r5() {
        // A ghost on the reading instrument that the brief does not declare
        // must be reported as an extra, not filtered away.
        let mut evidence = snare_evidence();
        evidence.onsets.push(onset(onset_key(240, 38), 40));
        evidence.onsets.sort();
        let failures = check_reed_like(&expectation(), &evidence);
        assert!(
            failures.iter().any(
                |(criterion, message)| *criterion == Criterion::R5 && message.contains("extra")
            ),
            "{failures:?}"
        );
    }

    #[test]
    fn an_untaught_roll_fails_r6() {
        let mut evidence = snare_evidence();
        for tick in [60, 120] {
            evidence.onsets.push(onset(onset_key(tick, 38), 40));
        }
        evidence.onsets.sort();
        let failures = check_reed_like(&expectation(), &evidence);
        assert!(
            failures.iter().any(|(criterion, message)| *criterion == Criterion::R6
                && message.contains("roll")),
            "{failures:?}"
        );
    }

    #[test]
    fn an_untaught_dynamic_layer_fails_r6() {
        let mut evidence = snare_evidence();
        // The brief expects an accented reading line; make one stroke a ghost.
        if let Some(first) = evidence.onsets.first_mut() {
            first.velocity = 20;
        }
        let failures = check_reed_like(&expectation(), &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, message)| *criterion == Criterion::R6
                    && message.contains("dynamic layer")),
            "{failures:?}"
        );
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
            articulation: Articulation::Center,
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
        assert_eq!(
            failures
                .iter()
                .map(|(criterion, _)| *criterion)
                .collect::<Vec<_>>(),
            vec![Criterion::R4],
            "{failures:?}"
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
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, MusicalProfileError::UnexpectedOnset { .. }))
        );
        assert!(
            !errors
                .iter()
                .any(|error| matches!(error, MusicalProfileError::ExpectedEventMissing { .. })),
            "the duplicated position still exists in the MIDI: {errors:?}"
        );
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

    fn assign(profile: &mut ExerciseAuthoringProfile, event: OnsetKey, limb: Limb) {
        for assignment in &mut profile.limb_assignments {
            if profile_key(&assignment.event, profile.meter) == event {
                assignment.limb = limb;
            }
        }
    }

    #[test]
    fn foot_limbs_reconcile_only_with_foot_instruments() {
        let hits = vec![hit(0, 38, 96, Hand::R), hit(480, 36, 96, Hand::Unknown)];
        let evidence = MusicalEvidence::from_hits(meter(), 480, &hits);
        let kick = key(1, 1, 1, 36);
        let mut kick_profile = profile(&evidence.keys());
        // A bare `F` marker (Hand::Unknown) resolved to a foot limb is valid.
        assign(&mut kick_profile, kick, Limb::Lf);
        assert_eq!(reconcile_with_midi(&kick_profile, &evidence), Vec::new());
        assign(&mut kick_profile, kick, Limb::Rf);
        assert_eq!(reconcile_with_midi(&kick_profile, &evidence), Vec::new());

        // A hand limb on a foot instrument is a contradiction.
        assign(&mut kick_profile, kick, Limb::Rh);
        assert!(
            reconcile_with_midi(&kick_profile, &evidence)
                .iter()
                .any(|error| matches!(
                    error,
                    MusicalProfileError::FootInstrumentNeedsFootLimb { .. }
                ))
        );

        // And a foot limb on a hand instrument is equally impossible.
        let snare_evidence =
            MusicalEvidence::from_hits(meter(), 480, &[hit(0, 38, 96, Hand::Unknown)]);
        let mut snare_profile = profile(&snare_evidence.keys());
        assign(&mut snare_profile, key(1, 0, 1, 38), Limb::Rf);
        assert!(
            reconcile_with_midi(&snare_profile, &snare_evidence)
                .iter()
                .any(|error| matches!(error, MusicalProfileError::FootLimbOnHandInstrument { .. }))
        );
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
        // Hand-authored from the musical brief, deliberately not derived from
        // `chester_evidence`: a parser or limb-map error must not be able to
        // rewrite the expectation that is supposed to catch it.
        let hat_cycle = vec![
            key(1, 0, 1, 42),
            key(1, 1, 1, 42),
            key(1, 2, 1, 42),
            key(1, 3, 1, 42),
        ];
        let kick_cycle = vec![key(1, 0, 1, 36), key(1, 2, 1, 36)];
        let reading = vec![key(1, 0, 1, 38), key(1, 3, 2, 38), key(2, 1, 2, 38)];
        let system = vec![
            key(1, 0, 1, 42),
            key(1, 1, 1, 42),
            key(1, 2, 1, 42),
            key(1, 3, 1, 42),
            key(2, 0, 1, 42),
            key(2, 1, 1, 42),
            key(2, 2, 1, 42),
            key(2, 3, 1, 42),
            key(1, 0, 1, 36),
            key(1, 2, 1, 36),
            key(2, 0, 1, 36),
            key(2, 2, 1, 36),
        ];
        let mut limbs = BTreeMap::new();
        for key in &system {
            limbs.insert(*key, if key.note == 42 { Limb::Rf } else { Limb::Lf });
        }
        for key in &reading {
            limbs.insert(*key, Limb::Rh);
        }
        // Independently authored dynamic layers: ordinary hat, accented kick,
        // accented reading snare.
        let dynamics = system
            .iter()
            .map(|key| (*key, if key.note == 42 { 1 } else { 2 }))
            .chain(reading.iter().map(|key| (*key, 2)))
            .collect();
        MusicalExpectation {
            meter: meter(),
            grid: grid(),
            reading,
            system,
            silences: Vec::new(),
            limbs,
            reading_limb: Some(Limb::Rh),
            fixed_limbs: BTreeSet::from([Limb::Rf, Limb::Lf]),
            fixed_cycles: BTreeMap::from([(Limb::Rf, hat_cycle), (Limb::Lf, kick_cycle)]),
            dynamics,
            // The reading line includes offbeats, so it moves between pulses.
            reading_moves_between_pulses: true,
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

    #[test]
    fn a_velocity_only_near_copy_is_reported_with_the_changed_values() {
        let quiet = MusicalEvidence::from_hits(
            meter(),
            480,
            &[hit(0, 38, 20, Hand::R), hit(480, 38, 20, Hand::R)],
        );
        let loud = MusicalEvidence::from_hits(
            meter(),
            480,
            &[hit(0, 38, 110, Hand::R), hit(480, 38, 20, Hand::R)],
        );
        let report = near_match(&quiet.onsets, &loud.onsets);
        assert_eq!(report.difference, MusicalDifference::VelocityOnly);
        assert_eq!(report.shared_onsets, 2);
        assert_eq!(report.velocity_changes.len(), 1);
        assert_eq!(report.velocity_changes[0].1, 20);
        assert_eq!(report.velocity_changes[0].2, 110);
    }

    #[test]
    fn the_shortest_repeating_period_is_found() {
        let once = vec![key(1, 0, 1, 38), key(1, 1, 2, 38)];
        let repeated: Vec<OnsetKey> = [0, 2, 4]
            .into_iter()
            .flat_map(|bar| {
                once.iter().map(move |key| OnsetKey {
                    bar: key.bar + bar,
                    ..*key
                })
            })
            .collect();
        assert_eq!(shortest_bar_period(&repeated), Some(2));
        assert_eq!(shortest_bar_period(&once), None);
    }

    #[test]
    fn a_declared_transfer_needs_a_real_role_change() {
        let from = key(1, 0, 1, 38);
        let to = key(1, 0, 1, 42);
        let transfer = TransferDeclaration {
            from,
            to,
            from_role: LineRole::Reading,
            to_role: LineRole::System,
        };
        assert_eq!(
            compare_with_transfers(&[from], &[to], std::slice::from_ref(&transfer)),
            Ok(MusicalDifference::DeclaredTransfer {
                transfers: vec![(from, to)]
            })
        );
        let unchanged_role = TransferDeclaration {
            to_role: LineRole::Reading,
            ..transfer.clone()
        };
        assert_eq!(
            compare_with_transfers(&[from], &[to], &[unchanged_role]),
            Err(TransferError::RolesNotChanged)
        );
        let moved = TransferDeclaration {
            to: key(2, 0, 1, 42),
            ..transfer.clone()
        };
        assert_eq!(
            compare_with_transfers(&[from], &[key(2, 0, 1, 42)], &[moved]),
            Err(TransferError::PositionChanged)
        );
        assert_eq!(
            compare_with_transfers(&[from], &[to], &[]),
            Err(TransferError::UndeclaredChange)
        );
    }

    #[test]
    fn fingerprints_keep_profile_limbs_silences_and_cycle_length() {
        let evidence = snare_evidence();
        let reading: BTreeSet<OnsetKey> = evidence.key_set();
        let limbs = BTreeMap::from([(key(1, 0, 1, 38), Limb::Rf)]);
        let base = evidence.fingerprints_with_context(
            &reading,
            &BTreeSet::new(),
            &[(3, QuarterPosition::new(1, 1))],
            Some(4),
            Some(&limbs),
        );
        let different_limb = evidence.fingerprints_with_context(
            &reading,
            &BTreeSet::new(),
            &[(3, QuarterPosition::new(1, 1))],
            Some(4),
            Some(&BTreeMap::from([(key(1, 0, 1, 38), Limb::Lf)])),
        );
        let different_silence = evidence.fingerprints_with_context(
            &reading,
            &BTreeSet::new(),
            &[(3, QuarterPosition::new(2, 1))],
            Some(4),
            Some(&limbs),
        );
        let different_cycle = evidence.fingerprints_with_context(
            &reading,
            &BTreeSet::new(),
            &[(3, QuarterPosition::new(1, 1))],
            Some(2),
            Some(&limbs),
        );
        assert_ne!(base.limb, different_limb.limb);
        assert_ne!(base.silence, different_silence.silence);
        assert_ne!(base.cycle, different_cycle.cycle);
    }

    #[test]
    fn a_declared_cycle_must_repeat_exactly() {
        let cycle = vec![key(1, 0, 1, 38), key(1, 1, 2, 38)];
        let repeated = vec![
            key(1, 0, 1, 38),
            key(1, 1, 2, 38),
            key(2, 0, 1, 38),
            key(2, 1, 2, 38),
        ];
        assert!(pattern_repeats(&repeated, 1, 2));
        // A displaced second cycle is not a repeat.
        let displaced = vec![
            key(1, 0, 1, 38),
            key(1, 1, 2, 38),
            key(2, 0, 1, 38),
            key(2, 3, 2, 38),
        ];
        assert!(!pattern_repeats(&displaced, 1, 2));
        // The declared cycle length is exact, not an upper bound.
        assert!(!pattern_repeats(&cycle, 1, 2));
    }

    #[test]
    fn r8_accepts_only_the_declared_parent_objective() {
        let parent = vec![key(1, 0, 1, 38), key(1, 2, 1, 38)];
        let child = vec![key(1, 0, 1, 38), key(1, 2, 1, 38), key(1, 3, 2, 38)];
        let allowed = BTreeSet::from([key(1, 3, 2, 38)]);
        assert!(check_r8_parent_objective(&child, &parent, &allowed).is_empty());
        assert!(
            check_r8_parent_objective(&parent, &parent, &allowed)
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R8)
        );
        let mut extra = child.clone();
        extra.push(key(2, 0, 1, 38));
        assert!(
            check_r8_parent_objective(&extra, &parent, &allowed)
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R8)
        );
    }

    #[test]
    fn c9_rejects_changing_the_reading_and_the_system_together() {
        let reading = vec![key(1, 0, 1, 38)];
        let system = vec![key(1, 1, 1, 42)];
        assert!(check_c9_separate_changes(&reading, &system, &reading, &[]).is_empty());
        assert!(
            check_c9_separate_changes(&reading, &system, &[], &[])
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C9)
        );
    }

    #[test]
    fn c10_rejects_fingerprint_views_that_collapse_together() {
        let evidence = snare_evidence();
        let reading: BTreeSet<OnsetKey> = BTreeSet::from([key(1, 0, 1, 38)]);
        let fingerprints = evidence.fingerprints(&reading, &BTreeSet::new());
        assert!(check_c10_independent_fingerprints(&fingerprints).is_empty());
        let collapsed = Fingerprints {
            system: fingerprints.reading.clone(),
            ..fingerprints
        };
        assert!(
            check_c10_independent_fingerprints(&collapsed)
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C10)
        );
    }

    #[test]
    fn c7_requires_reader_only_only_once_reading_moves_between_pulses() {
        let evidence = chester_evidence();
        let mut expected = chester_expectation();
        // The reading line is the hat line, which lies entirely on system
        // pulses: no reader-only position remains. One hat stays on a system
        // pulse it does not read, so an anchor-only position survives.
        expected.reading_limb = Some(Limb::Rf);
        expected.limbs.insert(key(2, 3, 1, 42), Limb::Lf);
        expected.reading_moves_between_pulses = false;
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            !failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C7),
            "entry-level reading may stay on the system pulses: {failures:?}"
        );
        expected.reading_moves_between_pulses = true;
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C7),
            "once reading moves between pulses a reader-only attack is required: {failures:?}"
        );
    }

    #[test]
    fn c7_requires_an_anchor_only_level() {
        let evidence = chester_evidence();
        let mut expected = chester_expectation();
        // Keep only system positions that are also reading positions: the
        // shared level survives but the anchor-only level disappears.
        expected.system.retain(|key| {
            expected
                .reading
                .iter()
                .any(|reading| reading.bar == key.bar && reading.offset == key.offset)
        });
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C7),
            "{failures:?}"
        );
    }

    fn sparse_line_evidence() -> MusicalEvidence {
        // Two sparse bars followed by two empty bars: the fixture is reusable
        // for rest and trailing-silence checks.
        MusicalEvidence::from_hits(
            meter(),
            480,
            &[hit(0, 38, 96, Hand::R), hit(6 * 480, 38, 96, Hand::L)],
        )
    }

    fn in_context_ghost_evidence() -> MusicalEvidence {
        // A ghost sits in the same bar as the reading line, not in a padding bar.
        MusicalEvidence::from_hits(
            meter(),
            480,
            &[
                hit(0, 38, 100, Hand::R),
                hit(0, 42, 30, Hand::R),
                hit(480, 38, 100, Hand::L),
            ],
        )
    }

    #[test]
    fn inventory_reconciliation_rejects_offsets_and_accepts_subsets() {
        let base: BTreeSet<String> = ["a", "b", "c"].into_iter().map(String::from).collect();
        let additions: BTreeSet<String> = ["d", "e"].into_iter().map(String::from).collect();
        let current: BTreeSet<String> = base.union(&additions).cloned().collect();
        let delta = reconcile_inventory(&base, &current, &additions).expect("declared additions");
        assert_eq!(delta.added, additions);
        assert_eq!(delta.unchanged, base);
        // One addition plus one deletion has the same count as the base, but
        // the deletion is still reported and cannot offset the addition.
        let offsetting: BTreeSet<String> = ["a", "b", "d"].into_iter().map(String::from).collect();
        let declared: BTreeSet<String> = ["d".to_string()].into_iter().collect();
        let errors = reconcile_inventory(&base, &offsetting, &declared)
            .expect_err("a deletion cannot offset an addition");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, InventoryError::Removed(_)))
        );
        // A subset of the tranche can be demonstrated before every ticket lands.
        let subset: BTreeSet<String> = ["d".into()].into();
        let partial: BTreeSet<String> = base.union(&subset).cloned().collect();
        assert!(reconcile_inventory(&base, &partial, &subset).is_ok());
    }

    #[test]
    fn a_reencoded_clone_at_another_ppq_is_still_a_duplicate() {
        let low = MusicalEvidence::from_hits(
            meter(),
            480,
            &[hit(0, 38, 96, Hand::R), hit(480, 38, 96, Hand::R)],
        );
        let high = MusicalEvidence::from_hits(
            meter(),
            960,
            &[hit(0, 38, 96, Hand::R), hit(960, 38, 96, Hand::R)],
        );
        assert_eq!(
            compare(&low.keys(), &high.keys()),
            MusicalDifference::Duplicate
        );
    }

    #[test]
    fn continuous_eighths_are_not_a_valid_reading_brief() {
        let hits: Vec<ExpectedHit> = (0..16)
            .map(|index| hit(index * 240, 38, 96, Hand::R))
            .collect();
        let evidence = MusicalEvidence::from_hits(meter(), 480, &hits);
        let mut expected = expectation();
        expected.reading = evidence.keys();
        expected.limbs = expected
            .reading
            .iter()
            .map(|key| (*key, Limb::Rh))
            .collect();
        expected.silences.clear();
        let failures = check_reed_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R3),
            "{failures:?}"
        );
    }

    #[test]
    fn a_drag_substituted_for_silence_fails_r4_and_r6() {
        let evidence = MusicalEvidence::from_hits(
            meter(),
            480,
            &[hit(0, 38, 96, Hand::R), hit(60, 38, 40, Hand::R)],
        );
        let mut expected = expectation();
        expected.reading = vec![key(1, 0, 1, 38)];
        expected.limbs = BTreeMap::from([(key(1, 0, 1, 38), Limb::Rh)]);
        expected.silences = vec![(1, QuarterPosition::ZERO)];
        let failures = check_reed_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R4),
            "{failures:?}"
        );
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::R6),
            "{failures:?}"
        );
    }

    #[test]
    fn a_wrong_foot_breaks_the_declared_fixed_cycle() {
        let evidence = chester_evidence();
        let mut expected = chester_expectation();
        let first_hat = expected.fixed_cycles[&Limb::Rf][0];
        expected.limbs.insert(first_hat, Limb::Lf);
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C4),
            "{failures:?}"
        );
    }

    #[test]
    fn sparse_and_ghost_fixtures_drive_the_same_checks() {
        let sparse = sparse_line_evidence();
        assert_eq!(sparse.onset_span_bars(), 2);
        assert_eq!(
            sparse.span_with_trailing(QuarterPosition::from_ticks(8 * 480, 480), meter()),
            3
        );
        let ghost = in_context_ghost_evidence();
        let reading: BTreeSet<OnsetKey> = BTreeSet::from([key(1, 0, 1, 38), key(1, 1, 1, 38)]);
        let with_ghost = ghost.fingerprints(&reading, &BTreeSet::new());
        let without_ghost = MusicalEvidence::from_hits(
            meter(),
            480,
            &[hit(0, 38, 100, Hand::R), hit(480, 38, 100, Hand::L)],
        )
        .fingerprints(&reading, &BTreeSet::new());
        assert_ne!(with_ghost.dynamics, without_ghost.dynamics);
    }

    fn exercise_fixture(
        id: &str,
        title: &str,
        ticks_per_beat: u16,
        tempo_bpm: f64,
        track_name: &str,
        hits: Vec<ExpectedHit>,
    ) -> Exercise {
        let end_tick = hits
            .iter()
            .map(|hit| hit.tick + hit.raw_duration_ticks.unwrap_or(0))
            .max()
            .unwrap_or(0);
        Exercise {
            id: id.into(),
            title: title.into(),
            content_hash: format!("incidental-{id}"),
            schema_version: 1,
            ticks_per_beat,
            tempo_bpm,
            tempo_map: vec![TempoChange {
                tick: 0,
                beat: 0.0,
                bpm: tempo_bpm,
            }],
            end_tick,
            meter_numerator: 4,
            meter_denominator: 4,
            hits,
            track_names: vec![track_name.into()],
            playable_tracks: Vec::new(),
            selected_track: 0,
            warnings: Vec::new(),
        }
    }

    fn reencode(source: &ExpectedHit, ticks_per_beat: u16) -> ExpectedHit {
        let factor = u64::from(ticks_per_beat / 480);
        ExpectedHit {
            tick: source.tick * factor,
            beat: source.tick as f64 * factor as f64 / f64::from(ticks_per_beat),
            notation_beat: source.tick as f64 * factor as f64 / f64::from(ticks_per_beat),
            raw_duration_ticks: source.raw_duration_ticks.map(|duration| duration * factor),
            ..source.clone()
        }
    }

    fn hash_keys(keys: &[OnsetKey]) -> String {
        digest(&keys.iter().map(ToString::to_string).collect::<Vec<_>>())
    }

    #[test]
    fn a_renamed_reencoded_clone_is_still_a_duplicate() {
        // Two real exercise fixtures: different ID, title, track name and PPQ
        // resolution, identical music.
        let original_hits = vec![
            hit(0, 38, 96, Hand::R),
            hit(480, 38, 96, Hand::L),
            hit(960, 42, 80, Hand::R),
        ];
        let original = exercise_fixture(
            "original",
            "Original",
            480,
            100.0,
            "Snare",
            original_hits.clone(),
        );
        let renamed = exercise_fixture(
            "renamed-copy",
            "A completely different title",
            960,
            100.0,
            "Drum Kit Track 7",
            original_hits.iter().map(|hit| reencode(hit, 960)).collect(),
        );
        let left = MusicalEvidence::from_exercise(&original);
        let right = MusicalEvidence::from_exercise(&renamed);
        assert_eq!(
            compare(&left.keys(), &right.keys()),
            MusicalDifference::Duplicate
        );
        let empty = BTreeSet::new();
        assert_eq!(
            left.fingerprints(&left.key_set(), &empty),
            right.fingerprints(&right.key_set(), &empty),
            "metadata and encoding do not change any fingerprint"
        );
    }

    #[test]
    fn an_extra_tempo_or_articulation_change_is_not_a_duplicate() {
        let hits = vec![hit(0, 38, 96, Hand::R), hit(480, 38, 96, Hand::R)];
        let slow = MusicalEvidence::from_exercise(&exercise_fixture(
            "slow",
            "Slow",
            480,
            80.0,
            "Snare",
            hits.clone(),
        ));
        let fast = MusicalEvidence::from_exercise(&exercise_fixture(
            "fast", "Fast", 480, 120.0, "Snare", hits,
        ));
        // Tempo does not change the onset identity...
        assert_eq!(
            compare(&slow.keys(), &fast.keys()),
            MusicalDifference::Duplicate
        );
        // ...but the structure view records it.
        let empty = BTreeSet::new();
        assert_ne!(
            slow.fingerprints(&slow.key_set(), &empty).structure,
            fast.fingerprints(&fast.key_set(), &empty).structure
        );

        let center = MusicalEvidence::from_hits(meter(), 480, &[hit(0, 38, 96, Hand::R)]);
        let rim = MusicalEvidence::from_hits(
            meter(),
            480,
            &[ExpectedHit {
                articulation: Articulation::Rim,
                ..hit(0, 38, 96, Hand::R)
            }],
        );
        assert_eq!(
            compare(&center.keys(), &rim.keys()),
            MusicalDifference::Duplicate
        );
        assert_ne!(
            center.fingerprints(&center.key_set(), &empty).dynamics,
            rim.fingerprints(&rim.key_set(), &empty).dynamics,
            "a rim instead of a centre is a real articulation change"
        );
    }

    #[test]
    fn repeated_padding_is_reported_as_an_addition() {
        let base = snare_evidence();
        let mut padded = base.clone();
        let padding: Vec<MusicalOnset> = base
            .onsets
            .iter()
            .filter(|onset| onset.bar == 1)
            .map(|onset| MusicalOnset {
                bar: 5,
                ..onset.clone()
            })
            .collect();
        padded.onsets.extend(padding.iter().cloned());
        padded.onsets.sort();
        let mut added: Vec<OnsetKey> = padding.iter().map(MusicalOnset::key).collect();
        added.sort();
        assert_eq!(
            compare(&base.keys(), &padded.keys()),
            MusicalDifference::Added(added),
            "a repeated padding bar is new material, not a duplicate"
        );
    }

    #[test]
    fn a_paradiddle_reading_brief_fails_r3() {
        // A paradiddle (RLRR LRLL) repeated every bar is one bar-onset
        // pattern, so it does not exercise reading across changing bars.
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
        let hits: Vec<ExpectedHit> = (0..2)
            .flat_map(|bar| {
                hands
                    .iter()
                    .enumerate()
                    .map(move |(index, hand)| hit(bar * 1920 + index as u64 * 240, 38, 96, *hand))
            })
            .collect();
        let evidence = MusicalEvidence::from_hits(meter(), 480, &hits);
        let mut expected = expectation();
        expected.reading = evidence.keys();
        expected.limbs = expected
            .reading
            .iter()
            .map(|key| (*key, Limb::Rh))
            .collect();
        expected.silences.clear();
        let failures = check_reed_like(&expected, &evidence);
        assert_eq!(
            failures
                .iter()
                .map(|(criterion, _)| *criterion)
                .collect::<Vec<_>>(),
            vec![Criterion::R3],
            "{failures:?}"
        );
    }

    #[test]
    fn a_changed_anchor_breaks_the_fixed_cycle() {
        let evidence = chester_evidence();
        let mut expected = chester_expectation();
        let anchor = expected.fixed_cycles[&Limb::Rf][0];
        expected.fixed_cycles.get_mut(&Limb::Rf).unwrap()[0] = OnsetKey {
            offset: QuarterPosition::new(1, 2),
            ..anchor
        };
        let failures = check_chester_like(&expected, &evidence);
        assert_eq!(
            failures
                .iter()
                .map(|(criterion, _)| *criterion)
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([Criterion::C4]),
            "{failures:?}"
        );
    }

    #[test]
    fn a_ghost_outside_groove_bars_fails_c7() {
        let mut evidence = chester_evidence();
        evidence.onsets.push(MusicalOnset {
            bar: 3,
            offset: QuarterPosition::ZERO,
            note: 38,
            channel: 9,
            velocity: 30,
            instrument: Instrument::Snare,
            hand: Hand::R,
            articulation: Articulation::Center,
        });
        evidence.onsets.sort();
        let mut expected = chester_expectation();
        // Resolve the ghost's limb so C1 passes: the failure must be about its
        // bar, not about a missing assignment.
        expected.limbs.insert(key(3, 0, 1, 38), Limb::Lh);
        let failures = check_chester_like(&expected, &evidence);
        assert!(
            failures
                .iter()
                .any(|(criterion, message)| *criterion == Criterion::C7
                    && message.contains("outside groove")),
            "{failures:?}"
        );
        assert!(
            !failures
                .iter()
                .any(|(criterion, _)| *criterion == Criterion::C1),
            "{failures:?}"
        );
    }

    #[test]
    fn assessment_material_cannot_leak_into_a_teaching_sequence() {
        let reading = expectation().reading;
        let teaching = profile(&reading);
        let mut assessment = profile(&reading);
        assessment.exercise_id = "assessment-example".into();
        assessment.role = LearningRole::Assessment;
        assessment.assessment_reference = Some(teaching.exercise_id.clone());
        assessment
            .inapplicable_fields
            .retain(|field| field.field != ProfileField::AssessmentReference);
        let profiles = vec![assessment, teaching];
        let errors = validate_sequence(&profiles, &["assessment-example"], SequenceKind::Teaching)
            .expect_err("assessment material leaked into a teaching sequence");
        assert!(
            errors.iter().any(|error| matches!(
                error,
                crate::authoring::AuthoringError::AssessmentMaterialInSequence { .. }
            )),
            "{errors:?}"
        );
        validate_sequence(&profiles, &["assessment-example"], SequenceKind::Assessment)
            .expect("an assessment sequence may use assessment material");
    }

    #[test]
    fn tranche_fixtures_reconcile_subsets_and_the_complete_set() {
        let base: BTreeSet<String> = LEGACY_PROFILE_EXEMPT_IDS
            .iter()
            .map(|id| id.to_string())
            .collect();
        assert_eq!(base.len(), 70);
        // #569-#578: 20 teaching/consolidation files plus one matched
        // assessment in #572. Synthetic IDs stand in for the future assets so
        // the reconciliation can be demonstrated before they land.
        let teaching: BTreeSet<String> = (1..=20)
            .map(|index| format!("tranche-569-578-teaching-{index:02}"))
            .collect();
        let assessment: BTreeSet<String> = ["tranche-572-assessment".to_string()].into();
        let complete_additions: BTreeSet<String> = teaching.union(&assessment).cloned().collect();
        assert_eq!(complete_additions.len(), 21);
        assert!(
            teaching.is_disjoint(&assessment),
            "the matched assessment is isolated from the teaching subset"
        );

        // Subsets reconcile before every ticket lands.
        for subset in [
            teaching.iter().take(3).cloned().collect::<BTreeSet<_>>(),
            teaching.clone(),
        ] {
            let current: BTreeSet<String> = base.union(&subset).cloned().collect();
            let delta = reconcile_inventory(&base, &current, &subset).expect("subset reconciles");
            assert_eq!(delta.added, subset);
            assert_eq!(delta.unchanged, base);
        }

        // The complete fixture set reconciles: 70 baseline + 21 additions.
        let complete: BTreeSet<String> = base.union(&complete_additions).cloned().collect();
        assert_eq!(complete.len(), 91);
        let delta = reconcile_inventory(&base, &complete, &complete_additions)
            .expect("complete tranche reconciles");
        assert_eq!(delta.added, complete_additions);

        // Same count, different ID: a replacement cannot offset an addition.
        let replaced: BTreeSet<String> = base
            .union(&teaching)
            .cloned()
            .chain(["tranche-undeclared".to_string()])
            .collect();
        let errors = reconcile_inventory(&base, &replaced, &teaching)
            .expect_err("an undeclared addition is reported");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, InventoryError::UnexpectedAddition(_)))
        );

        // A declared addition that did not land is reported, not skipped.
        let incomplete: BTreeSet<String> = base
            .union(&teaching.iter().skip(1).cloned().collect())
            .cloned()
            .collect();
        let errors = reconcile_inventory(&base, &incomplete, &teaching)
            .expect_err("a missing addition is reported");
        assert!(
            errors
                .iter()
                .any(|error| matches!(error, InventoryError::MissingAddition(_)))
        );
    }

    #[test]
    fn a_musical_mutation_regenerates_its_hash_and_still_fails() {
        let original = vec![key(1, 0, 1, 38), key(1, 1, 1, 38)];
        let original_hash = hash_keys(&original);
        let mut mutated = original.clone();
        mutated[1] = key(1, 1, 1, 42);
        let mutated_hash = hash_keys(&mutated);
        // The incidental content hash is regenerated for the mutation...
        assert_ne!(original_hash, mutated_hash);
        // ...so a hash comparison is not what rejects it; the musical
        // predicate is, and it names the actual difference.
        assert_eq!(compare(&original, &mutated), MusicalDifference::Different);
        // Re-hashing an unchanged fixture stays a duplicate: the fixture is
        // not trivially different because of the hash.
        assert_eq!(hash_keys(&original), original_hash);
        assert_eq!(compare(&original, &original), MusicalDifference::Duplicate);
    }
}
