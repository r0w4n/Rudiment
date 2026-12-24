// Gap-cycle resolution. Pure so the executed-bar phase, click scale and
// feedback mapping can be tested without a browser or the audio clock.
//
// The cycle (D5) is a function of EXECUTED bars - loop repetitions and
// non-contiguous selections included - never of elapsed wall clock. Rust
// owns the stored `GapCycle` record and its lenient clamping
// (`crates/core/src/practice.rs`); this module is the single executable
// policy used by click scheduling, presentation and feedback filtering.

// Supported bound for each bar count, mirroring `GapCycle::MAX_BARS`.
export const GAP_MAX_BARS = 8;

// NaN-safe clamping: an absent or non-numeric count means "disabled" rather
// than an unschedulable cycle.
const clampBars = value => Number.isFinite(value) ? Math.min(GAP_MAX_BARS, Math.max(0, Math.round(value))) : 0;

// Clamp an untrusted stored/launch gap into a schedulable cycle. `quietBars`
// 0 is the disabled cycle; the other fields are inert then. Missing or
// invalid fields keep today's continuous click. `barOrigin` carries the
// executed bars already performed before this attempt's axis (resume,
// repeat-until-good retries and continuous chunk relaunches); a non-finite
// or negative shift stays at zero.
export function normaliseGap(gap) {
  const audible = clampBars(Number(gap?.audibleBars));
  const quiet = clampBars(Number(gap?.quietBars));
  const rawVolume = Number(gap?.quietVolume);
  const rawOrigin = Number(gap?.barOrigin);
  return {
    audibleBars: Math.max(1, audible),
    quietBars: quiet,
    quietVolume: Number.isFinite(rawVolume) ? Math.min(1, Math.max(0, rawVolume)) : 0,
    hideVisual: gap?.hideVisual === true,
    barOrigin: Number.isFinite(rawOrigin) ? Math.max(0, Math.round(rawOrigin)) : 0,
  };
}

export function gapActive(gap) {
  return Number.isFinite(gap?.quietBars) && gap.quietBars > 0;
}

// The cycle position of a timeline bar index. `bar` counts bars on the
// attempt's timeline from its first practice bar; `barOrigin` shifts it onto
// the session's executed-bar axis (bars performed before this attempt began,
// carried across resumes and relaunches). Negative positions (count-in beats
// projected before the first practice bar) are never part of the cycle.
export function gapPhase(gap, bar) {
  if (!gapActive(gap) || !Number.isFinite(bar) || bar < 0) return null;
  const executed = gap.barOrigin + Math.floor(bar);
  const cycle = gap.audibleBars + gap.quietBars;
  return (executed % cycle) >= gap.audibleBars ? 'quiet' : 'audible';
}

// The relative click multiplier for a bar: full level in audible bars, the
// quiet volume in quiet ones. A disabled or pre-cycle bar keeps the full
// level, so a muted beat pattern (level 0) can never be re-introduced.
export function gapClickScale(gap, bar) {
  return gapPhase(gap, bar) === 'quiet' ? gap.quietVolume : 1;
}

// Fully unsupported timing: the quiet bars play nothing AND hide their
// visual cues. The presentation distinguishes this from quiet-audio
// practice, which still sounds (and may keep its visible cues).
export function gapUnsupported(gap) {
  return gapActive(gap) && gap?.hideVisual === true && gap.quietVolume <= 0;
}

// The executed bar index containing a transport-axis beat. `offset` is the
// attempt's first practice beat on that axis, `meter` the bar length in
// beats; loop repetitions and non-contiguous selections are already expanded
// into the axis, so the index continues across them.
export function executedBarOf(beat, offset, meter) {
  if (!Number.isFinite(beat) || !Number.isFinite(offset) || !(Number.isFinite(meter) && meter > 0)) {
    return null;
  }
  return Math.floor((beat - offset) / meter + 0.000001);
}

// Whether a display-projected live judgement (notation feedback or the
// highway's judgement lanes) belongs to a quiet bar and must be suppressed.
// `bars` is the selected source-bar list (display axis), `barBeats` the bar
// length on that axis; `iteration` is the zero-based repetition. The
// executed bar is counted from the first pass, which is the session's first
// bar: the scorer's expected beats stay on that expanded timeline across a
// resume, so the mapping needs no per-attempt shift, and `gapPhase` applies
// the carried `barOrigin` internally — the same convention the click
// scheduler uses. Preference follows where the feedback paints: the expected
// position, falling back to the actual one for unmatched strikes. Unknown
// positions stay visible.
export function gapSuppressesJudgement(gap, context, entry) {
  if (!gap?.hideVisual || !gapActive(gap)) return false;
  const { bars, barBeats } = context;
  if (!Array.isArray(bars) || !bars.length || !(Number.isFinite(barBeats) && barBeats > 0)) {
    return false;
  }
  const display = Number.isFinite(entry?.expected_beat) ? entry.expected_beat : entry?.actual_beat;
  if (!Number.isFinite(display)) return false;
  const local = bars.findIndex(bar => {
    const start = Number(bar) * barBeats;
    return display >= start - 0.000001 && display < start + barBeats - 0.000001;
  });
  if (local < 0) return false;
  const iteration = Number.isFinite(entry?.iteration) ? Math.max(0, Math.floor(entry.iteration)) : 0;
  return gapPhase(gap, iteration * bars.length + local) === 'quiet';
}
