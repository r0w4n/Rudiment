//! Saturating numeric conversions used by the browser UI.
//!
//! Rust float-to-integer `as` casts saturate out-of-range values and map NaN to
//! zero. These helpers keep that behaviour explicit without repeating lint
//! suppressions at every call site.

/// Converts a float to `usize` with Rust's saturating cast rules.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn saturating_usize(value: f64) -> usize {
    value as usize
}

/// Converts a float to `u64` with Rust's saturating cast rules.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn saturating_u64(value: f64) -> u64 {
    value as u64
}

/// Converts a float to `i32` with Rust's saturating cast rules.
#[allow(clippy::cast_possible_truncation)]
pub(super) fn saturating_i32(value: f64) -> i32 {
    value as i32
}

/// Truncates a catalogue stage index to the `u8` stage id used by the UI.
#[allow(clippy::cast_possible_truncation)]
pub(super) fn stage_index_u8(index: usize) -> u8 {
    index as u8
}

/// Converts a count to `f64`; app counts stay well below 2^52.
#[allow(clippy::cast_precision_loss)]
pub(super) fn count_as_f64(value: usize) -> f64 {
    value as f64
}
