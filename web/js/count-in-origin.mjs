// Count-in origin projection for a tempo change.
//
// The transport applies a tempo change at `changeTime` (Tone.now()), which is
// one scheduler look-ahead ahead of the audible instant. Beats between the
// audible read and that effective time still elapse at the old tempo, so the
// remaining count must be measured on the transport's own tick axis at the
// change time, then projected with the new tempo.
//
// Returns null when the first practice beat is already inside the look-ahead
// horizon: the change takes effect after it, so its existing origin stays
// authoritative.
export function countInOriginAudioTime({ changeTime, transportBeatsAtChange, countBeats, bpm }) {
  const remaining = countBeats - transportBeatsAtChange;
  if (!(remaining > 0) || !(bpm > 0)) return null;
  return changeTime + (remaining * 60) / bpm;
}

// Whether a tempo change must re-project the count-in origin.
//
// The pre-practice window is the transport's own progress: the first practice
// beat is at transport beat `countBeats`, independent of the selected bar
// offset. The exercise beat is clamped to the selection offset during the
// count-in, so comparing it with zero only recognises a count-in for a
// selection starting at beat 0. An adopted (continuation) run has no count-in:
// its boundary origin is already authoritative.
export function countInOriginNeedsReprojection({ elapsedBeats, countBeats, adopted }) {
  return !adopted && countBeats > 0 && elapsedBeats < countBeats;
}
