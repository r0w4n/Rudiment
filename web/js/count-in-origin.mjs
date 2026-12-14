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
