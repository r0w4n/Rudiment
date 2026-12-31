// Project scheduled reference-note audio times into the performance clock
// from the run's pinned origin.
//
// The run's scoring origin is pinned once at launch (or adopted at a seamless
// handoff). A reference schedule that re-samples the audio/performance output
// correlation for every note can shift later notes by the correlation residual
// when the output-timestamp anchor switches or resamples inside the scheduling
// loop, so its relative spacing no longer matches the tempo grid the scorer
// uses. Projecting from the one pinned origin keeps every note on the same
// linear audio-to-performance mapping as the scoring grid.
/** @param {number} baseAudioTime @param {number} basePerformanceTime @param {number} audioTime */
export function referencePerformanceTime(baseAudioTime, basePerformanceTime, audioTime) {
  return basePerformanceTime + (audioTime - baseAudioTime) * 1000;
}
