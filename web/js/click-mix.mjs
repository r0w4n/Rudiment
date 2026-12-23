// Metronome click-mix resolution. Pure so the gain precedence can be tested
// without a browser or the audio clock.
//
// A mix holds one relative level (0..1) per click role. Exactly one level is
// resolved for each scheduled click, and the audio layer multiplies it by the
// single master metronome gain - never a second per-grid multiplier.

export const CLICK_POSITIONS = 5;

const level = value => Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 1;

// Clamp an untrusted stored/UI mix into the audible range. Missing fields keep
// the current sound (all 1), so older saved records migrate leniently.
export function normaliseClickMix(mix) {
  return {
    accent: level(mix?.accent ?? 1),
    main: level(mix?.main ?? 1),
    subdivisions: Array.from({ length: CLICK_POSITIONS }, (_, index) => level(mix?.subdivisions?.[index] ?? 1)),
  };
}

// The single level for a click at `position` within its beat. The bar
// downbeat is an accent regardless of position; position 0 is the main pulse;
// everything else is the intervening subdivision at that slot.
export function clickLevel(mix, position, barAccent) {
  if (barAccent) return mix?.accent ?? 1;
  const slot = Math.max(0, Math.round(position));
  if (slot === 0) return mix?.main ?? 1;
  return mix?.subdivisions?.[Math.min(slot, CLICK_POSITIONS) - 1] ?? 1;
}
