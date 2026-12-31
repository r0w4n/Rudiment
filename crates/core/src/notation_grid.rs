//! Notation grid inference that preserves valid starting offsets.
//!
//! The engraved representation deliberately keeps the authored offbeat timing:
//! metronome, playback and scoring all use `ExpectedHit::beat`, and notation
//! uses `ExpectedHit::notation_beat`. The grid must therefore preserve a
//! consistent phase (for example the and-of-beat principals in PAS20 Flam and
//! PAS31 Drag) instead of rounding every onset to beat zero. On-beat fixtures
//! infer phase zero and keep their existing behaviour.

/// Nearest written note value not greater than `beats`.
pub(super) fn nearest_written_value(beats: f64) -> f64 {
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

const CANDIDATE_GRIDS: [f64; 13] = [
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

fn canonical_phase(phase: f64, grid: f64) -> f64 {
    let mut normalized = phase.rem_euclid(grid);
    if normalized > grid - 0.001 {
        normalized = 0.0;
    }
    if normalized > grid * 0.5 + 0.001 {
        normalized -= grid;
    }
    if normalized.abs() < 0.001 {
        0.0
    } else {
        normalized
    }
}

fn phase_error(positions: &[f64], grid: f64, phase: f64) -> f64 {
    positions
        .iter()
        .map(|position| {
            let residual = (position - phase).rem_euclid(grid);
            residual.min(grid - residual)
        })
        .sum()
}

fn infer_phase(positions: &[f64], grid: f64) -> f64 {
    let mut candidates = vec![0.0];
    for position in positions {
        let candidate = canonical_phase(position.rem_euclid(grid), grid);
        if !candidates
            .iter()
            .any(|existing| (existing - candidate).abs() < 0.001)
        {
            candidates.push(candidate);
        }
    }
    candidates
        .into_iter()
        .min_by(|left, right| {
            phase_error(positions, grid, *left)
                .total_cmp(&phase_error(positions, grid, *right))
                .then_with(|| left.abs().total_cmp(&right.abs()))
                .then_with(|| left.total_cmp(right))
        })
        .unwrap_or(0.0)
}

fn grid_error(intervals: &[f64], grid: f64) -> Option<f64> {
    let errors: Vec<f64> = intervals
        .iter()
        .map(|interval| {
            let multiple = (*interval / grid).round().max(1.0);
            (interval - multiple * grid).abs()
        })
        .collect();
    (errors.iter().copied().fold(0.0, f64::max) <= 0.06).then(|| errors.iter().sum::<f64>())
}

fn select_grid(intervals: &[f64]) -> f64 {
    CANDIDATE_GRIDS
        .into_iter()
        .filter_map(|grid| grid_error(intervals, grid).map(|error| (grid, error)))
        .min_by(|(left_grid, left_error), (right_grid, right_error)| {
            left_error
                .total_cmp(right_error)
                .then_with(|| right_grid.total_cmp(left_grid))
        })
        .map_or(0.25, |(grid, _)| grid)
}

/// Infers the rhythmic grid and its starting phase from onset positions.
pub(super) fn rhythmic_grid(positions: &[f64]) -> (f64, f64) {
    let intervals: Vec<f64> = positions
        .windows(2)
        .map(|pair| pair[1] - pair[0])
        .filter(|interval| *interval > 0.001)
        .collect();
    let grid = select_grid(&intervals);
    (grid, infer_phase(positions, grid))
}

/// Quantises an onset to the grid while preserving its inferred phase.
pub(super) fn quantize_to_grid(beat: f64, grid: f64, phase: f64) -> f64 {
    let snapped = ((beat - phase) / grid).round() * grid + phase;
    if snapped.abs() < 0.001 { 0.0 } else { snapped }
}
