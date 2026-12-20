// Layout of the visual metronome's indicators. One indicator exists per click
// step in a bar, grouped by the underlying beat: each beat owns its main
// indicator followed by `subdivision - 1` subdivision indicators. Pure so the
// grouping and sequencing can be tested without a browser or the audio clock.

// Total indicators in one bar.
export function metronomeSteps(meter, subdivision) {
  return Math.max(1, Math.round(meter)) * Math.max(1, Math.round(subdivision));
}

// Flat indicator index for a transport step, wrapped into the current bar.
// Count-in steps are negative, so wrap instead of truncating.
export function metronomeStepIndex(step, meter, subdivision) {
  const total = metronomeSteps(meter, subdivision);
  return ((Math.round(step) % total) + total) % total;
}

// Whether a transport step is a main beat (the first step of its group).
export function isMetronomeMainBeat(step, subdivision) {
  const steps = Math.max(1, Math.round(subdivision));
  return ((Math.round(step) % steps) + steps) % steps === 0;
}

// Everything the light scheduler needs about one transport step.
export function metronomeIndicator(step, meter, subdivision) {
  const steps = Math.max(1, Math.round(subdivision));
  const index = metronomeStepIndex(step, meter, subdivision);
  return {
    index,
    group: Math.floor(index / steps),
    stepWithinBeat: index % steps,
    main: index % steps === 0,
  };
}
