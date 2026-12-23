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

// One main beat's role from the pattern codes ("A"/"N"/"M"). An empty code
// string is the standard pattern: first beat accented, the rest normal.
export function beatState(codes, beat) {
  const pattern = typeof codes === 'string' ? codes : '';
  if (!pattern) return beat === 0 ? 'accent' : 'normal';
  const code = pattern[Math.max(0, Math.round(beat))];
  return code === 'A' ? 'accent' : code === 'M' ? 'muted' : 'normal';
}

// Whether a click uses the accented sample. An explicit pattern owns the
// decision (a main beat set to Normal really is normal, even on beat 1); the
// standard pattern keeps the bar downbeat accented. Subdivision clicks never
// take the accent.
export function clickAccented(position, barAccent, beat, pattern) {
  const state = beatState(pattern, beat);
  if (state === 'muted') return false;
  if (state === 'accent') return Math.max(0, Math.round(position)) === 0;
  return !pattern && barAccent;
}

// The single level for a click at `position` within its beat. A muted main
// beat silences every click in that beat, including its subdivisions, so a
// mix can never re-introduce a muted pulse. Otherwise an accented main beat
// uses the accent level, position 0 is the main pulse and everything else is
// the intervening subdivision at that slot.
export function clickLevel(mix, position, barAccent, beat = 0, pattern = '') {
  const state = beatState(pattern, beat);
  if (state === 'muted') return 0;
  // The default pattern keeps the old downbeat behaviour for every position.
  if (!pattern && barAccent) return mix?.accent ?? 1;
  const slot = Math.max(0, Math.round(position));
  const accented = state === 'accent';
  if (accented && slot === 0) return mix?.accent ?? 1;
  if (slot === 0) return mix?.main ?? 1;
  return mix?.subdivisions?.[Math.min(slot, CLICK_POSITIONS) - 1] ?? 1;
}
