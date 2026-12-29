// Conventional percussion staff positions, keyed by the classified
// instrument name Rust reports for live strikes. Each instrument engraves at
// one position, shared by every GM note of that instrument above, so the kit
// reads as the standard descending ladder — bass f/4, floor tom a/4, snare
// c/5, mid tom d/5, high tom e/5, then cymbals above (ride f/5/x, hi-hat
// g/5/x, crash a/5/x). No non-snare instrument may share the snare's c/5
// slot, and unknown instruments must not be misrepresented as snare, so they
// use the "other" cross-notehead glyph rather than the plain snare notehead.
export const instrumentStaffKeys = {
  kick: 'f/4',
  snare: 'c/5',
  closed_hat: 'g/5/x',
  open_hat: 'g/5/x',
  pedal_hat: 'd/4/x',
  ride: 'f/5/x',
  crash: 'a/5/x',
  tom: 'd/5',
  tom1: 'e/5',
  tom2: 'd/5',
  tom3: 'a/4',
  other_percussion: 'c/5/x',
  unknown: 'c/5/x',
};
// Accessible names for unmatched-marker feedback, matching the engraving
// vocabulary (never "snare" for a non-snare strike).
export const instrumentMarkerLabels = {
  kick: 'kick',
  snare: 'snare',
  closed_hat: 'closed hi-hat',
  open_hat: 'open hi-hat',
  pedal_hat: 'pedal hi-hat',
  ride: 'ride',
  crash: 'crash',
  tom: 'tom',
  tom1: 'high tom',
  tom2: 'mid tom',
  tom3: 'floor tom',
  other_percussion: 'other percussion',
  unknown: 'unknown percussion',
};
export const instrumentMarkerLabel = (instrument) => instrumentMarkerLabels[instrument] ?? 'other percussion';
export function pitchForHit(hit) {
  const note = Number(hit.note),
    byNote = {
      35: 'f/4',
      36: 'f/4',
      37: 'c/5/x',
      38: 'c/5',
      39: 'a/5/x',
      40: 'c/5',
      41: 'a/4',
      42: 'g/5/x',
      43: 'a/4',
      44: 'd/4/x',
      45: 'd/5',
      46: 'g/5/x',
      47: 'd/5',
      48: 'e/5',
      49: 'a/5/x',
      50: 'e/5',
      51: 'f/5/x',
      52: 'a/5/x',
      53: 'f/5/D2',
      54: 'g/5/x',
      55: 'a/5/x',
      56: 'c/5',
      57: 'a/5/x',
      58: 'c/5/x',
      59: 'f/5/x',
      60: 'd/5',
      61: 'b/4',
      62: 'c/5/x',
      63: 'c/5',
      64: 'g/4',
      65: 'd/5',
      66: 'a/4',
      67: 'f/5',
      68: 'c/5',
      69: 'g/5/x',
      70: 'g/5/x',
      71: 'a/5/x',
      72: 'f/5/x',
      73: 'c/5/x',
      74: 'e/5/x',
      75: 'd/5',
      76: 'f/5',
      77: 'b/4',
      78: 'g/4/x',
      79: 'c/5/x',
      80: 'a/5/x',
      81: 'a/5/x',
    };
  if (Number.isInteger(note) && byNote[note]) return byNote[note];
  // Instrument fallback for hits without a usable GM note number (for
  // example live kit strikes classified through device-specific bindings).
  return instrumentStaffKeys[hit.instrument] ?? 'c/5/x';
}
