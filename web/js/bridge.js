import * as Tone from 'tone';
import { createPresentationHost } from './presentation-host.mjs';
import { createHighwaySvg } from './highway-svg.mjs';
import { countInOriginAudioTime, countInOriginNeedsReprojection } from './count-in-origin.mjs';
import { isMetronomeMainBeat, metronomeIndicator } from './metronome-lights.mjs';
import { clickAccented, clickGridBeats, clickLevel, normaliseClickMix } from './click-mix.mjs';
import { executedBarOf, gapClickScale, gapPhase, gapUnsupported, normaliseGap } from './gap-click.mjs';
import { createExerciseLoad } from './exercise-load.mjs';
import { createMidiInput } from './midi-input.mjs';
import { createStorage } from './storage.mjs';
import { createNotation } from './notation.mjs';

const bridgeUrl =
  document.currentScript?.src || document.querySelector('script[src*="bridge.js"]')?.src || document.baseURI;
const publicAsset = (path) => new URL(path, bridgeUrl).toString();
// Build identity for the diagnostic drawer and HUD. Bump together with the
// bridge cache-busting query in web/index.html.
const BRIDGE_BUILD = '20261210-1';
// Session-only diagnostic switches for the playhead-smoothness investigation.
// URL parameters seed them so existing links and browser tests keep working;
// the Settings drawer toggles them at runtime so iPad experiments do not
// require URL editing. Nothing here persists: a reload always restores normal
// operation, and diagnostic mode never alters scoring, saving or playback
// unless the switch itself says so (the scoring/UI tick, which is also the
// only switch that suppresses result saving).
const diagnosticsParams = new URLSearchParams(location.search);
const diagnosticsDefault = {
  referenceOverlay: diagnosticsParams.get('playhead-debug') === '1',
  visualFeedback: !['0', 'off', 'false'].includes(
    (diagnosticsParams.get('visual-hits') || diagnosticsParams.get('feedback') || '').toLowerCase(),
  ),
  metronomeVisual: !['0', 'off', 'false'].includes((diagnosticsParams.get('metronome-animation') || '').toLowerCase()),
  metronomePulses: true,
  stateTick: true,
  autoScroll: true,
  // Disables the highway view entirely (renderer disposed, no updates) to
  // isolate its rendering overhead from the notation baseline.
  highwayDisabled: diagnosticsParams.get('highway-disable') === '1',
  perfCounters: globalThis.__RUDIMENT_PERF__ === true,
};
const diagnostics = { ...diagnosticsDefault };
if (diagnostics.referenceOverlay) document.documentElement.dataset.playheadDebug = '1';
// ---- Storage, profiles and history (issue 606) -----------------------------
// One storage instance owns the databases, profile transition locks and every
// personal write queue, so handover and session transactions share one
// ordering. The bridge supplies only platform integration as deferred
// callbacks; none of them is read during construction.
const storage = createStorage({
  stopAudio: () => audio.stop(),
  downloadJson,
  clearMidiPreference: () => {
    localStorage.removeItem(MIDI_INPUT_ID_KEY);
    localStorage.removeItem(MIDI_INPUT_IDENTITY_KEY);
  },
});
const {
  withDataStore,
  savedHighwayMode,
  saveHighwayMode,
  savedNotationTheme,
  saveNotationTheme,
  savedOnboardingSkip,
  saveOnboardingSkip,
  savedLibraryFilters,
  saveLibraryFilters,
  saveSession,
  loadSessions,
  loadSessionPage,
  sessionLoadStats,
  loadSessionDetail,
  getCoachHistoryContext,
  saveCoachLesson,
  loadLatestCoachLesson,
  clearCoachHistory,
  saveWarmUpSession,
  loadWarmUpSessions,
  clearHistory,
  setPracticeActive,
  loadPracticeTime,
  saveSettings,
  loadSettings,
  saveProfile,
  loadProfiles,
  loadProfileRegistry,
  selectProfile,
  switchUser,
  enableMultiUser,
  addProfile,
  renameProfile,
  deleteProfile,
  resetLocalSetup,
  saveImport,
  loadImports,
  loadImport,
  deleteImport,
  saveLastImport,
  loadFavourites,
  saveFavourites,
  exportHistory,
  importHistory,
} = storage;
const exerciseLoad = createExerciseLoad({ withDataStore });
const {
  loadSavedImport,
  chooseMidi,
  loadBundled,
  loadBundledFromLibrary,
  fetchBundledMidi,
  cancelExerciseLoad,
  bindDrop,
} = exerciseLoad;
// Screen Wake Lock (issue 244): keep the display awake while the exercise
// view is open so hands-free practice is not interrupted by auto-lock. The
// browser may refuse or silently drop the lock (page hidden, low-power mode,
// unsupported browser, permission denial), so this stays defensive: requests
// are deduplicated, stale grants are released immediately, and a denial never
// starts a retry loop — reacquisition happens only on an explicit state
// change (visibility change or activation) while the exercise view is open.
// No artificial video/audio workaround is used and audio playback is
// untouched; an unsupported or denied lock must never affect practice.
const wakeLock = {
  handle: null,
  generation: 0,
  exerciseOpen: false,
  supported: typeof navigator !== 'undefined' && typeof navigator.wakeLock?.request === 'function',
  request() {
    if (!this.supported || !this.exerciseOpen || this.handle) return;
    // Requests while hidden reject with NotAllowedError, so they are never issued.
    if (document.visibilityState !== 'visible') return;
    const generation = ++this.generation;
    let pending;
    try {
      pending = navigator.wakeLock.request('screen');
    } catch {
      pending = null;
    }
    if (!pending) return;
    pending
      .then((handle) => {
        // A stale grant (released, deactivated or hidden meanwhile) is handed
        // straight back instead of being adopted as the current lock.
        if (generation !== this.generation || !this.exerciseOpen || this.handle) {
          handle.release?.().catch(() => {});
          return;
        }
        this.handle = handle;
        handle.addEventListener(
          'release',
          () => {
            this.handle = null;
          },
          { once: true },
        );
      })
      .catch(() => {
        /* Denied or unsupported: no retry loop. */
      });
  },
  release() {
    this.generation++;
    const handle = this.handle;
    this.handle = null;
    if (handle)
      handle.release?.().catch(() => {
        /* already released: nothing to do. */
      });
  },
  setActive(active) {
    this.exerciseOpen = active;
    if (active) this.request();
    else this.release();
  },
};
document.addEventListener('visibilitychange', () => {
  // Backgrounding always releases the lock (platform behaviour), so treat a
  // hidden page uniformly and let the release event clear any leftover
  // sentinel. Returning to an open exercise reacquires the lock when the
  // browser permits it.
  if (document.visibilityState === 'hidden') wakeLock.release();
  else if (wakeLock.exerciseOpen) wakeLock.request();
});
window.addEventListener('pagehide', () => wakeLock.release());
const clampVelocity = (velocity) => Math.max(1, Math.min(127, Number(velocity) || 1));
const velocityGain = (velocity) => {
  const normalised = (clampVelocity(velocity) - 1) / 126;
  return 0.025 + 0.975 * Math.pow(normalised, 1.7);
};
const velocityLayers = (velocity) => {
  const position = (clampVelocity(velocity) - 1) / 42;
  const lower = Math.min(3, Math.floor(position)),
    upper = Math.min(3, Math.ceil(position)),
    mix = position - lower;
  if (lower === upper) return [{ index: lower, weight: 1 }];
  return [
    { index: lower, weight: Math.cos((mix * Math.PI) / 2) },
    { index: upper, weight: Math.sin((mix * Math.PI) / 2) },
  ];
};
const audioErrorMessage = (error) => (error instanceof Error ? error.message : String(error ?? 'Unknown audio error'));
const metronomeSampleFiles = {
  woodblock: { accent: 'audio/woodblock-accent.wav', regular: 'audio/woodblock-regular.wav' },
  crisp: { accent: 'audio/click-accent.wav', regular: 'audio/click-regular.wav' },
  cowbell: { accent: 'audio/cowbell-accent.wav', regular: 'audio/cowbell-regular.wav' },
};
// Acoustic kit recordings from the same Virtuosity Drums mid-mic library as
// the snare, one entry per velocity zone (soft, medium, hard, accent). Crash,
// ride and pedal hi-hat exist only as three source zones, so their top zone
// repeats the hardest recording. tom2 (mid tom) is offline-derived from the
// tom1 (high tom) layers, pitch-shifted down four semitones; see ATTRIBUTION.md.
// The kick stays a single layer: the original deterministic synthesised thud
// (regenerate with scripts/generate-kick-sample.mjs), restored after the
// acoustic Virtuosity kick layers were rejected in audition (issue 140).
const drumLayerFiles = {
  kick: ['audio/kick.wav'],
  closed_hat: [
    'audio/closed-hat-soft.wav',
    'audio/closed-hat-medium.wav',
    'audio/closed-hat-hard.wav',
    'audio/closed-hat-accent.wav',
  ],
  open_hat: [
    'audio/open-hat-soft.wav',
    'audio/open-hat-medium.wav',
    'audio/open-hat-hard.wav',
    'audio/open-hat-accent.wav',
  ],
  pedal_hat: [
    'audio/pedal-hat-soft.wav',
    'audio/pedal-hat-medium.wav',
    'audio/pedal-hat-hard.wav',
    'audio/pedal-hat-hard.wav',
  ],
  tom1: ['audio/tom1-soft.wav', 'audio/tom1-medium.wav', 'audio/tom1-hard.wav', 'audio/tom1-accent.wav'],
  // Four velocity layers derived offline from the tom1 (high tom) layers,
  // pitch-shifted down four semitones (see ATTRIBUTION.md).
  tom2: ['audio/tom2-soft.wav', 'audio/tom2-medium.wav', 'audio/tom2-hard.wav', 'audio/tom2-accent.wav'],
  tom3: ['audio/tom3-soft.wav', 'audio/tom3-medium.wav', 'audio/tom3-hard.wav', 'audio/tom3-accent.wav'],
  crash: ['audio/crash-soft.wav', 'audio/crash-medium.wav', 'audio/crash-hard.wav', 'audio/crash-hard.wav'],
  ride: ['audio/ride-soft.wav', 'audio/ride-medium.wav', 'audio/ride-hard.wav', 'audio/ride-hard.wav'],
};
// Kit instruments whose percussion notation and classification are supported
// but for which the sound library currently has no sample. playDrum() leaves
// these silent (never substituting a snare sound). Every mapped kit
// instrument currently has samples, so this list stays empty; it remains the
// documented place where any future missing sample must be reported.
const unsupportedDrumSamples = [];
const metronomeSampleName = (path) => path.slice('audio/'.length, -'.wav'.length);
const PERFORMANCE_SAMPLE_CAP = 4096;
// Presented-playhead projection: dispatch lateness tolerance. At 60 Hz a
// frame's callbacks are dispatched within a few ms of its timestamp; only a
// late (catch-up) frame whose vsync slot was missed exceeds this. See the
// transport frame comment in audio.start for the anchor trade-off.
const FRAME_DISPATCH_TOLERANCE_MS = 10;
// Backward output-clock jitter a presented beat may absorb. getOutputTimestamp()
// updates its context/performance correlation at audio-callback cadence, so a
// callback whose performanceTime advanced marginally more than its contextTime
// correlates to a beat one or two milliseconds EARLIER than the previous
// frame's. Musical time never runs backwards within a run, so the presented
// projection clamps such jitter-sized steps to the last presented beat; a
// genuine reposition (loop restart, seek, restart) is far larger and passes
// through untouched.
const PRESENTED_JITTER_BEATS = 0.05;
const performanceProfile = {
  enabled: globalThis.__RUDIMENT_PERF__ === true,
  samples: new Map(),
  // Bounded history: endurance runs must not accumulate unbounded arrays whose
  // GC pauses skew the very timings being measured. Dropping the oldest
  // quarter once the cap is reached keeps recording amortised O(1); the cap
  // retains minutes of per-frame samples, far above the QA budgets' minimums.
  record(name, value) {
    if (!this.enabled || !Number.isFinite(value)) return;
    const values = this.samples.get(name) ?? [];
    if (values.length >= PERFORMANCE_SAMPLE_CAP) values.splice(0, PERFORMANCE_SAMPLE_CAP >> 2);
    values.push(value);
    this.samples.set(name, values);
  },
  reset() {
    this.samples.clear();
  },
  snapshot() {
    return Object.fromEntries([...this.samples].map(([name, values]) => [name, [...values]]));
  },
};
// Tone's implicit "now" includes a 100 ms scheduler look-ahead. That is
// correct for scheduling clicks, but ahead of what the listener hears NOW.
// Read the same transport at the audio output's current context time instead.
function elapsedTransportBeats(run, now) {
  const outputTime = audio.outputTime(now);
  // The output can still be playing the preceding run during look-ahead.
  if (outputTime < run.transportStart) return 0;
  const transport = Tone.getTransport();
  return transport.getTicksAtTime(outputTime) / transport.PPQ;
}
const transportBeat = (run, now = performance.now()) => run.offset + elapsedTransportBeats(run, now) - run.countBeats;
// The audible position of an adopted (continuation) successor's lead-in
// window (issue 158): the successor's beat axis pins beat 0 at its adopted
// boundary, so between the handoff and that boundary its raw axis reports
// the previous attempt's remaining tail as negative beats. The playhead
// projects those beats onto the previous bar's tail (main.rs continuation
// projection); the exposed audible clock must report the same continuous
// position, so a driver waiting on the transport beat can still dispatch a
// boundary hit at its actual audible time instead of at the successor's own
// axis. adoptTail is the previous attempt's remaining beats, so
// audible = raw + adoptTail continues the previous attempt's axis exactly.
const audibleBeat = (run, now = performance.now()) => {
  const raw = transportBeat(run, now);
  if (run.adoptTail > 0 && raw < run.offset) return Math.min(run.totalBeats, run.adoptTail + raw);
  return Math.min(run.totalBeats, raw);
};
const presentation = createPresentationHost(
  () => (audio.activeRun ? { beat: audibleBeat(audio.activeRun), tempoBpm: Tone.getTransport().bpm.value } : null),
  highwayError,
);
let highwayHandle = null,
  highwayObserver = null,
  highwaySelected = false;
function highwayError(error) {
  highwayObserver?.disconnect();
  highwayObserver = null;
  highwayHandle = null;
  const message = document.getElementById('highway-error');
  if (message) {
    message.textContent = `Highway unavailable: ${error instanceof Error ? error.message : String(error)}. Switch to Notation to view this exercise.`;
    message.classList.remove('hidden');
  }
}
function mountHighway() {
  const viewport = document.getElementById('highway-timeline'),
    message = document.getElementById('highway-error');
  if (!viewport || highwayHandle || diagnostics.highwayDisabled) return;
  if (message) {
    message.textContent = '';
    message.classList.add('hidden');
  }
  try {
    highwayHandle = presentation.mount(
      createHighwaySvg(
        viewport,
        performanceProfile.enabled ? (value) => performanceProfile.record('highway_render_ms', value) : null,
      ),
    );
    const resize = () => {
      const rect = viewport.getBoundingClientRect();
      highwayHandle?.resize({ width: rect.width, height: rect.height });
    };
    highwayObserver = new ResizeObserver(resize);
    highwayObserver.observe(viewport);
    resize();
  } catch (error) {
    highwayHandle?.dispose();
    highwayError(error);
  }
}
function setHighwayMode(selected) {
  highwaySelected = selected;
  if (selected) mountHighway();
  else {
    highwayObserver?.disconnect();
    highwayObserver = null;
    highwayHandle?.dispose();
    highwayHandle = null;
  }
}
function highwayExerciseChanged() {
  presentation.exerciseChanged();
  if (highwaySelected && !presentation.isActive()) mountHighway();
}
function tempoAtBeat(beat, map, initialBpm) {
  let bpm = initialBpm;
  for (const change of map) {
    if (change.beat > beat) break;
    bpm = change.bpm;
  }
  return bpm;
}
// Seconds elapsed on a run's transport timeline between transport beat 0 and
// the given transport beat, integrating the run's scheduled tempo segments
// (issue 127). The segments mirror the tempo events start() schedules on the
// transport, so boundary anchoring stays deterministic instead of sampling a
// boundary that has already passed.
function transportSecondsAtBeat(beats, segments) {
  const sorted = segments.slice().sort((a, b) => a.beat - b.beat);
  let seconds = 0,
    previous = 0,
    bpm = sorted.length ? sorted[0].bpm : 120;
  for (const segment of sorted) {
    if (segment.beat >= beats) break;
    if (segment.beat <= previous) continue;
    seconds += ((segment.beat - previous) * 60) / bpm;
    previous = segment.beat;
    bpm = segment.bpm;
  }
  return seconds + ((beats - previous) * 60) / bpm;
}
function transportPositionAtBeat(beat, meter) {
  const bars = Math.floor(beat / meter),
    within = beat - bars * meter;
  return `${bars}:${within}:0`;
}

function positionMetronomePopover() {
  const popup = document.getElementById('metronome-popover');
  if (!popup || popup.classList.contains('hidden')) return;
  popup.style.setProperty('--metronome-offset-y', '0px');
  popup.style.setProperty('--metronome-offset-x', '0px');
  const bounds = popup.getBoundingClientRect(),
    scale = bounds.width / popup.offsetWidth;
  // Media queries cannot observe CSS zoom: at 200% zoom a 720px-tall window
  // shows a ~360px viewport, yet max-height media queries keep seeing 720px
  // and the full-size popover then overflows the visible viewport. Mirror the
  // compact short-viewport layout with a class whenever the zoom-adjusted
  // visible height is compact-sized (the same 600px breakpoint the media
  // query uses). The class changes the laid-out size, so the clamping below
  // re-reads the geometry afterwards.
  const compact = Number.isFinite(scale) && scale > 0 && window.innerHeight / scale <= 600;
  popup.classList.toggle('metronome-compact', compact);
  const fitted = compact ? popup.getBoundingClientRect() : bounds;
  const offset = Math.max(8 - fitted.top, Math.min(0, window.innerHeight - 8 - fitted.bottom));
  popup.style.setProperty('--metronome-offset-y', `${offset / scale}px`);
  // The popover also anchors to fractional auto-column edges (the narrow
  // layouts right-align it to the metronome trigger), so its right edge can
  // land sub-pixel outside the viewport. Clamp horizontally with the same
  // 8px gutter the vertical clamp keeps.
  const xOffset = Math.max(8 - fitted.left, Math.min(0, window.innerWidth - 8 - fitted.right));
  popup.style.setProperty('--metronome-offset-x', `${xOffset / scale}px`);
}
let metronomePopoverObserver;
document.addEventListener('click', (event) => {
  if (!(event.target instanceof Element) || !event.target.closest('#visual-metronome')) return;
  requestAnimationFrame(() => {
    const popup = document.getElementById('metronome-popover');
    if (popup && !metronomePopoverObserver) {
      metronomePopoverObserver = new ResizeObserver(positionMetronomePopover);
      metronomePopoverObserver.observe(popup);
    }
    positionMetronomePopover();
  });
});
window.addEventListener('resize', positionMetronomePopover);
// A glanceable drummer-style display: the LEDs show beat position and a
// stronger downbeat. Pulses are queued from the same Tone callback and output
// timestamp as the audible click, so there is no independent visual timer to
// drift. The pulse animations are PRE-ARMED at schedule time (the transport
// knows each beat ~100 ms ahead): each dot's animation and its glow child get
// a future WAAPI startTime. The transport frame observes pulse timestamps only
// while performance counters are enabled.
const visualMetronome = {
  pending: [],
  lastStep: null,
  lastDiagnosticStep: null,
  lastArmedStep: null,
  lastDisplayBeat: null,
  // Cached root handle. The F16 audit found the metronome ran a
  // document.getElementById query inside every animation frame (render) and
  // every pulse observation (pulse) - all inside the same callback batch as
  // the notation playhead commit. The root is a static practice-control node,
  // so it is cached with an isConnected guard (same staleness policy as the
  // beat dots) and re-queried only if the node was ever replaced. The
  // light-direction cache below likewise avoids a per-beat
  // effect.getTiming()/updateTiming round trip on the animation timeline.
  // None of this changes when anything is armed: all timing decisions still
  // use the authoritative schedule time.
  root: null,
  metronomeRoot() {
    if (!this.root || !this.root.isConnected) this.root = document.getElementById('visual-metronome');
    return this.root;
  },
  schedule(performanceTime, beat, meter, subdivision) {
    // The two metronome switches are INDEPENDENT enables: the master
    // 'beat lights' controls labels and the current-dot highlight, while the
    // pulse sub-toggle enables its own elements even when the master is off.
    // Scheduling runs when either element is enabled.
    if (!(diagnostics.metronomeVisual || diagnostics.metronomePulses)) return;
    const subdivisionSteps = Math.max(1, Math.round(subdivision));
    const step = Math.round(beat * subdivisionSteps);
    // Keep the exact bar length: a 3/8 bar is 1.5 quarter notes and rounding it
    // would desynchronise the light wrap from the audible bar accent.
    const event = {
      performanceTime,
      beat,
      meter: Number.isFinite(meter) && meter > 0 ? meter : 1,
      step,
      subdivision: subdivisionSteps,
    };
    // Visual arming is independent of the optional timestamp observation queue.
    if (diagnostics.metronomePulses && performanceProfile.enabled) this.pending.push(event);
    if (step !== this.lastArmedStep) {
      this.lastArmedStep = step;
      // Only main beats arm the per-beat pulse. Subdivision steps must not
      // re-arm the beat dot's pulse: every re-seek slid the 180 ms pulse
      // forward to the latest sub-step's schedule time, so at subdivision 4
      // the pulse fired up to three quarters of a beat late and was
      // restarted mid-flight two to four times per beat.
      const onBeat = isMetronomeMainBeat(step, subdivisionSteps);
      // Optional per-channel arming-cost instrumentation, recorded only while
      // profiling is enabled: the F16 comparisons need labels/lights and
      // pulses scheduling separated from the audible beat and from
      // per-frame work, so each arming call is measured individually and can
      // be correlated with metronome_visual_jitter_ms and the audible click.
      if (diagnostics.metronomePulses && onBeat) {
        const pulseStart = performanceProfile.enabled ? performance.now() : 0;
        this.armPulse(event);
        if (pulseStart) performanceProfile.record('metronome_pulse_arm_ms', performance.now() - pulseStart);
      }
      // Every click step owns its own indicator, so each subdivision light is
      // armed in turn without re-seeking another dot's animation.
      if (diagnostics.metronomeVisual) {
        const lightStart = performanceProfile.enabled ? performance.now() : 0;
        this.armLights(event);
        if (lightStart) performanceProfile.record('metronome_lights_arm_ms', performance.now() - lightStart);
      }
    }
  },
  armPulse(event) {
    const root = this.metronomeRoot();
    if (!root) return;
    const dots = this.beatDots(root, event.meter, event.subdivision);
    const index = metronomeIndicator(event.step, event.meter, event.subdivision).index;
    const dot = dots[index];
    if (!dot) return;
    // The pulse is a GLOW-OPACITY animation only. It used to scale the dot
    // (1.9x on the downbeat, 1.65x elsewhere), which changed the indicator's
    // apparent size from click to click and made the main-beat diameters
    // depend on the pulse phase. Geometry now stays constant: the highlight
    // holds for the click interval and this glow decays over 180ms on top.
    // One animation per dot, re-used by seeking: a future startTime discards
    // any in-flight iteration and starts the keyframes exactly at the beat's
    // output time on the animation timeline.
    // The dot itself now never animates: `will-change:opacity` keeps its
    // compositing layer, and no transform effect is added or dropped at beat
    // boundaries - the situation the old WebKit repaint workaround guarded
    // against. Only the permanently mounted glow child's opacity runs.
    const glow = dot.firstElementChild;
    if (!glow) return;
    if (!glow.glowAnimation) {
      glow.glowAnimation = glow.animate([{ opacity: 0 }, { opacity: 1, offset: 0.45 }, { opacity: 0 }], {
        duration: 180,
        easing: 'linear',
      });
    }
    glow.glowAnimation.startTime = event.performanceTime;
  },
  beatDots(root, meter, subdivision) {
    const key = `${(Number.isFinite(meter) ? meter : 1).toFixed(3)}:${Math.max(1, Math.round(subdivision))}`;
    if (!this.dots?.[0]?.isConnected || this.dotsKey !== key) {
      // The reactive markup replaces the group when the metre or subdivision
      // changes; release the previous dots' highlight before adopting the new
      // layout so no stale indicator stays lit.
      if (this.dots)
        this.dots.forEach((dot) => {
          dot.classList.remove('current');
          dot.lightAnimation?.cancel();
          dot.lightAnimation = null;
          dot.lightDirection = null;
          const glow = dot.firstElementChild;
          glow?.glowAnimation?.cancel();
          if (glow) glow.glowAnimation = null;
        });
      this.dots = [...root.querySelectorAll('.visual-metronome-beats i')];
      this.dotsKey = key;
    }
    return this.dots;
  },
  armLights(event) {
    const root = this.metronomeRoot();
    if (!root) return;
    const dots = this.beatDots(root, event.meter, event.subdivision);
    const index = metronomeIndicator(event.step, event.meter, event.subdivision).index;
    const next = dots[index];
    if (!next) return;
    // Re-arm nothing when the same indicator owns the step (the count-in seam
    // deliberately holds the downbeat light through the handoff), but release
    // ANY other lit dot rather than only the remembered index: a markup swap
    // or a missed transition must never leave a second indicator lit.
    const lit = dots.filter((dot) => dot.classList.contains('current'));
    if (lit.length === 1 && lit[0] === next) return;
    for (const dot of lit) if (dot !== next) this.lightTransition(dot, false, event.performanceTime);
    if (!next.classList.contains('current')) this.lightTransition(next, true, event.performanceTime);
  },
  lightTransition(dot, lit, startTime) {
    // Only the opacity of a static highlight (including its shadow) changes.
    // Backwards fill holds the previous appearance during audio look-ahead.
    dot.classList.toggle('current', lit);
    if (!dot.lightAnimation) {
      dot.lightAnimation = dot.lastElementChild.animate([{ opacity: 0 }, { opacity: 1 }], {
        duration: 90,
        fill: 'backwards',
      });
      dot.lightDirection = null;
    }
    // updateTiming allocates and revalidates the effect's timing on every
    // call; the direction only ever flips with the lit state, so skip the
    // write when it already matches. The startTime seek below is what puts
    // the animation on the audible timeline and always runs.
    const direction = lit ? 'normal' : 'reverse';
    if (dot.lightDirection !== direction) {
      dot.lightAnimation.effect.updateTiming({ direction });
      dot.lightDirection = direction;
    }
    dot.lightAnimation.startTime = startTime;
  },
  // Turn every lit indicator off at an exact audio-timeline moment. Gap
  // cycles release the visual timing reference precisely when a quiet bar
  // begins, instead of holding the last audible bar's highlight while the
  // per-step arming is suppressed.
  release(performanceTime) {
    if (!diagnostics.metronomeVisual) return;
    const root = this.metronomeRoot();
    if (!root) return;
    // One explicit query per release (once per quiet-bar boundary): the
    // cached dots may belong to a replaced markup group, and the release
    // must never leave a stale dot lit.
    const dots = root.querySelectorAll('.visual-metronome-beats i');
    for (const dot of dots) if (dot.classList.contains('current')) this.lightTransition(dot, false, performanceTime);
  },
  // The trigger's accessible name keeps the current tempo (the visible BPM
  // label is reactive) and adds the live transport state. During the count-in
  // it says "count-in" rather than an unexplained uppercase "COUNT IN".
  accessibleLabel(detail) {
    const root = this.metronomeRoot();
    const bpm = root?.querySelector('.visual-metronome-label')?.textContent?.trim();
    return `Metronome settings${bpm ? `, ${bpm}` : ''}${detail ? `, ${detail}` : ''}`;
  },
  pulse(event) {
    const root = this.metronomeRoot();
    if (!root) return;
    performanceProfile.record('metronome_visual_jitter_ms', performance.now() - event.performanceTime);
    // Publish scheduled and observed timing for profiling and browser tests.
    root.dataset.pulse = String(event.step);
    root.dataset.scheduledAt = String(event.performanceTime);
  },
  render(beat, meter, subdivision, now, gap = null, preparation = null) {
    const gapSuppressed = Boolean(gap?.suppressed);
    const gapUnsupported = Boolean(gap?.unsupported);
    if (diagnostics.metronomeVisual) {
      const root = this.metronomeRoot();
      if (!root) return;
      // The label follows the bar, not a rounded beat count: a 3/8 bar is 1.5
      // quarters and a 5/16 bar is 1.25, so floor(position) alone would keep
      // announcing a beat that the bar has already left. N is the reserved
      // cell count (ceil) and the position wraps on the exact bar length.
      meter = Number.isFinite(meter) && meter > 0 ? meter : 1;
      const meterCells = Math.max(1, Math.ceil(meter));
      // Preparation is a phase, not an absolute position (issue 782): with a
      // later bar selected, the score-axis beat stays nonnegative through the
      // count-in, so `beat < 0` announced PLAY for the whole lead-in. The run
      // passes its real phase and relative count beat instead.
      const count = Boolean(preparation?.active);
      const beatInBar = count
        ? Math.max(0, Math.min(meterCells - 1, Math.floor(((preparation.beat % meter) + meter) % meter)))
        : Math.min(meterCells - 1, Math.floor(((beat % meter) + meter) % meter));
      const last = this.lastDisplayBeat;
      // The suppressed-visual state joins the change detection: a 1-beat bar
      // always shows beatInBar 0, so the quiet transition must not depend on
      // it, and the unsupported distinction must update independently too.
      if (
        !last ||
        last.count !== count ||
        last.beatInBar !== beatInBar ||
        last.meter !== meter ||
        last.gapSuppressed !== gapSuppressed ||
        last.gapUnsupported !== gapUnsupported
      ) {
        this.lastDisplayBeat = { count, beatInBar, meter, gapSuppressed, gapUnsupported };
        if (!last) root.classList.add('active');
        if (!last || last.count !== count) root.classList.toggle('count-in', count);
        root.classList.toggle('gap-quiet', gapSuppressed);
        // Fully unsupported timing (silent quiet bars with hidden cues) is
        // styled more strongly than quiet-audio practice so the two
        // conditions stay visually distinct, in the label and on the strip.
        root.classList.toggle('gap-unsupported', gapSuppressed && gapUnsupported);
        root.setAttribute(
          'aria-label',
          this.accessibleLabel(
            `${count ? 'count-in' : 'PLAY'}, beat ${beatInBar + 1} of ${meterCells}${gapSuppressed ? ' — quiet bar' + (gapUnsupported ? ', no timing support' : '') : ''}`,
          ),
        );
      }
      if (performanceProfile.enabled) {
        const step = Math.floor(beat * Math.max(1, subdivision));
        if (step !== this.lastDiagnosticStep) {
          this.lastDiagnosticStep = step;
          root.dataset.step = String(step);
          if (root.dataset.beat !== String(beatInBar + 1)) root.dataset.beat = String(beatInBar + 1);
        }
      }
    }
    while (diagnostics.metronomePulses && this.pending.length && this.pending[0].performanceTime <= now + 8) {
      const event = this.pending.shift();
      if (event.step !== this.lastStep) {
        this.lastStep = event.step;
        this.pulse(event);
      }
    }
  },
  // Labels/current-dot teardown for the master switch alone.
  clearLabels() {
    const root = this.metronomeRoot();
    if (!root) return;
    root.classList.remove('count-in');
    root.classList.remove('gap-quiet');
    root.classList.remove('gap-unsupported');
    root.classList.remove('active');
    this.lastDisplayBeat = null;
    this.lastDiagnosticStep = null;
    delete root.dataset.beat;
    delete root.dataset.step;
    if (this.dots)
      this.dots.forEach((dot) => {
        dot.classList.remove('current');
        dot.lightAnimation?.cancel();
        dot.lightAnimation = null;
        dot.lightDirection = null;
      });
    root.setAttribute('aria-label', this.accessibleLabel());
  },
  stop() {
    this.pending.length = 0;
    this.lastStep = null;
    this.lastDiagnosticStep = null;
    this.lastArmedStep = null;
    this.lastDisplayBeat = null;
    this.dots = null;
    this.dotsKey = null;
    const root = this.metronomeRoot();
    if (!root) return;
    root.classList.remove('active', 'count-in', 'gap-quiet', 'gap-unsupported');
    delete root.dataset.beat;
    delete root.dataset.step;
    delete root.dataset.pulse;
    delete root.dataset.scheduledAt;
    root.querySelectorAll('.visual-metronome-beats i').forEach((dot) => {
      dot.classList.remove('current');
      dot.lightAnimation?.cancel();
      dot.lightAnimation = null;
      dot.lightDirection = null;
      const glow = dot.firstElementChild;
      glow?.glowAnimation?.cancel();
      if (glow) glow.glowAnimation = null;
    });
  },
  // Pause teardown: freeze the metronome's visual beat position instead of
  // clearing it. The currently highlighted dot keeps its 'current' class (the
  // cancelled highlight animation falls back to the CSS opacity, so the lit
  // dot - including the downbeat accent - stays illuminated), while the
  // compositor animations are released so nothing advances while the
  // transport is stopped. The next run's stop()/arming rebuilds the lit state
  // from actual playback timing; no beat is invented to restore the picture.
  freeze() {
    this.pending.length = 0;
    this.lastStep = null;
    this.lastDiagnosticStep = null;
    this.lastArmedStep = null;
    this.lastDisplayBeat = null;
    this.dots = null;
    this.dotsKey = null;
    const root = this.metronomeRoot();
    if (!root) return;
    // Keep the frozen dot's 'current' class (the cancelled highlight falls
    // back to the CSS opacity, so the lit dot - including the downbeat
    // accent - stays illuminated), but drop the run classes exactly as a
    // pause always has: the BPM label returns to its inactive styling while
    // playback is stopped.
    delete root.dataset.beat;
    delete root.dataset.step;
    delete root.dataset.pulse;
    delete root.dataset.scheduledAt;
    root.classList.remove('active', 'count-in', 'gap-quiet', 'gap-unsupported');
    root.querySelectorAll('.visual-metronome-beats i').forEach((dot) => {
      dot.lightAnimation?.cancel();
      dot.lightAnimation = null;
      dot.lightDirection = null;
      const glow = dot.firstElementChild;
      glow?.glowAnimation?.cancel();
      if (glow) glow.glowAnimation = null;
    });
  },
};

// Deferred scoring/UI tick: the transport frame decides when scoring work is
// due, but the work itself runs as a separate macrotask instead of inside the
// animation-frame callback batch that the browser must follow with that
// frame's style, layout and paint steps. A zero-delay timeout is NOT a
// presentation fence: it typically lands after the dispatching frame's
// rendering steps, but it can be clamped or run directly before the next
// frame's callbacks, so scoring work still shares the interval between two
// rendering opportunities and can delay the next playhead commit. The
// deferral removes the tick from the same-frame callback batch; it does not
// and cannot guarantee an isolated budget. Scoring watermarks are monotonic,
// so when ticks queue up faster than they run, keeping only the newest
// pending tick cannot lose scoring state - the newer tick's advance subsumes
// everything the older one would have confirmed.
let pendingTick = null,
  pendingTickTimer = 0;
function deferTick(fn) {
  pendingTick = fn;
  if (!pendingTickTimer) pendingTickTimer = setTimeout(flushPendingTick, 0);
}
function flushPendingTick() {
  if (pendingTickTimer) {
    clearTimeout(pendingTickTimer);
    pendingTickTimer = 0;
  }
  const fn = pendingTick;
  pendingTick = null;
  if (fn) fn();
}
// Deferred-tick cost, recorded into the HUD's preallocated ring so the
// measurement itself allocates nothing. Only collected while a diagnostic
// mode is active, per the project's opt-in profiling policy.
function recordTickDuration(ms) {
  if (!(diagnostics.referenceOverlay || performanceProfile.enabled)) return;
  playheadHud.ticks[playheadHud.tickIndex] = ms;
  playheadHud.tickIndex = (playheadHud.tickIndex + 1) % PLAYHEAD_HUD_WINDOW;
  playheadHud.tickCount = Math.min(playheadHud.tickCount + 1, PLAYHEAD_HUD_WINDOW);
}
// On-device readout for the playhead-smoothness investigation: live frame
// pacing and deferred-tick cost. Deliberately independent of the reference
// overlay: it samples the PRODUCTION transport frame's own cadence and is
// shown whenever any measurement mode is active (reference overlay or
// performance counters), so production pacing can be measured without the
// overlay's visual overhead distorting perception or the GPU load.
//
// The readout itself must not disturb what it measures: on the iPad the
// frame budget sits close to its edge, and an earlier version of this HUD
// visibly jittered playback by re-sorting copied arrays, filtering and
// spreading twice a second. Statistics are now computed from preallocated
// ring buffers in a single allocation-free pass, and the DOM text is only
// written when it changes. The thresholds are 60 Hz-aware: a frame that runs
// 18.5-24 ms is late for its vsync and visible as micro-jitter even though
// older p95/>25 ms gauges read clean.
const PLAYHEAD_HUD_WINDOW = 128,
  PLAYHEAD_HUD_VSYNC_MS = 18.5,
  PLAYHEAD_HUD_BUCKETS = 132;
const playheadHud = {
  element: null,
  lastPaint: 0,
  lastText: '',
  frames: new Float64Array(PLAYHEAD_HUD_WINDOW),
  frameCount: 0,
  frameIndex: 0,
  ticks: new Float64Array(PLAYHEAD_HUD_WINDOW),
  tickCount: 0,
  tickIndex: 0,
  histogram: new Uint32Array(PLAYHEAD_HUD_BUCKETS),
  active() {
    return diagnostics.referenceOverlay || performanceProfile.enabled;
  },
  syncVisibility() {
    if (this.active()) this.show();
    else this.hide();
  },
  show() {
    if (this.element?.isConnected) return;
    this.element = document.createElement('div');
    this.element.className = 'playhead-debug-hud';
    this.element.setAttribute('aria-hidden', 'true');
    document.body.appendChild(this.element);
  },
  hide() {
    this.element?.remove();
    this.lastText = '';
  },
  reset() {
    this.frameCount = 0;
    this.frameIndex = 0;
    this.tickCount = 0;
    this.tickIndex = 0;
    this.lastPaint = 0;
  },
  sample(frameIntervalMs) {
    this.frames[this.frameIndex] = frameIntervalMs;
    this.frameIndex = (this.frameIndex + 1) % PLAYHEAD_HUD_WINDOW;
    this.frameCount = Math.min(this.frameCount + 1, PLAYHEAD_HUD_WINDOW);
  },
  // Single allocation-free pass over a ring buffer: max, threshold counts and
  // a 0.5 ms histogram from which percentiles are read. The histogram array
  // is reused across calls; nothing here allocates on the measurement path.
  scan(values, count, index) {
    this.histogram.fill(0);
    let max = 0,
      overVsync = 0,
      over25 = 0;
    for (let seen = 0; seen < count; seen++) {
      const position = (index + seen) % PLAYHEAD_HUD_WINDOW,
        value = values[position];
      if (value > max) max = value;
      if (value > PLAYHEAD_HUD_VSYNC_MS) overVsync++;
      if (value > 25) over25++;
      this.histogram[
        value >= 65.5 ? PLAYHEAD_HUD_BUCKETS - 1 : Math.min(PLAYHEAD_HUD_BUCKETS - 1, Math.round(value * 2))
      ]++;
    }
    return { max, overVsync, over25, count };
  },
  percentileOf(scanResult, p) {
    const total = scanResult.count;
    if (!total) return Number.NaN;
    let accumulated = 0;
    for (let bucket = 0; bucket < PLAYHEAD_HUD_BUCKETS; bucket++) {
      accumulated += this.histogram[bucket];
      if (accumulated >= total * p) return bucket / 2;
    }
    return Number.NaN;
  },
  render(now) {
    if (now - this.lastPaint < 500) return;
    this.lastPaint = now;
    if (!this.element?.isConnected) {
      // Self-healing creation so URL-seeded diagnostic pages get the HUD
      // without an explicit init call at module scope (TDZ ordering).
      if (!this.active()) return;
      this.show();
    }
    const frameStats = this.scan(this.frames, this.frameCount, this.frameIndex);
    const frameP95 = this.percentileOf(frameStats, 0.95);
    const frameP99 = this.percentileOf(frameStats, 0.99);
    // Reuse the same histogram for the tick window.
    const tickStats = this.scan(this.ticks, this.tickCount, this.tickIndex);
    const tickP95 = this.percentileOf(tickStats, 0.95);
    const fixed = (value) => (Number.isFinite(value) ? value.toFixed(1) : '—');
    const text = `build ${BRIDGE_BUILD} · rAF p95 ${fixed(frameP95)} / p99 ${fixed(frameP99)} / max ${fixed(frameStats.max)} ms · >${PLAYHEAD_HUD_VSYNC_MS} ms: ${frameStats.overVsync} · >25 ms: ${frameStats.over25} · tick p95 ${fixed(tickP95)} / max ${fixed(tickStats.max)} ms`;
    if (text !== this.lastText) {
      this.lastText = text;
      this.element.textContent = text;
    }
  },
  snapshot() {
    const frameStats = this.scan(this.frames, this.frameCount, this.frameIndex);
    const frameP95 = this.percentileOf(frameStats, 0.95);
    const frameP99 = this.percentileOf(frameStats, 0.99);
    const tickStats = this.scan(this.ticks, this.tickCount, this.tickIndex);
    return {
      build: BRIDGE_BUILD,
      frame_p95: frameP95,
      frame_p99: frameP99,
      frame_max: frameStats.max,
      frame_over18_5: frameStats.overVsync,
      frame_over25: frameStats.over25,
      frame_n: frameStats.count,
      tick_p95: this.percentileOf(tickStats, 0.95),
      tick_max: tickStats.max,
      tick_n: tickStats.count,
    };
  },
};

// Maps a transport beat to the notated score beat shown to the user. Count-in
// beats are transport time, not playable exercise beats: for a later selected
// range they numerically overlap the preceding bar, so the playhead stays
// hidden (-1) until the selected playback offset begins.
function scoreBeatForDisplay(musicalBeat, offset, options) {
  if (musicalBeat < offset) return -1;
  const rangeStart = Number(options.displayRangeStart) || 0,
    rangeBeats = Math.max(0.001, Number(options.displayRangeBeats) || options.exerciseBeats);
  const position = (((musicalBeat - rangeStart) % rangeBeats) + rangeBeats) % rangeBeats;
  const bars = options.displayBars,
    barIndex = Math.floor(position / options.meter);
  return Array.isArray(bars) && bars.length
    ? Number(bars[Math.min(barIndex, bars.length - 1)]) * options.meter + position - barIndex * options.meter
    : rangeStart + position;
}

// Tone.Transport is the single musical transport; source nodes use callback audio time.
const audio = {
  raw: null,
  snareGain: null,
  clickGain: null,
  master: null,
  clickMix: normaliseClickMix(null),
  beatPattern: '',
  // Gap-cycle launch state (D5). Frozen per launch like the count-in, and
  // kept after the run ends so the pause-flush's final feedback commit still
  // filters against the same cycle the run used.
  gap: normaliseGap(null),
  buffers: [],
  buffersPromise: null,
  drumBuffers: {},
  drumBuffersPromise: null,
  drumSampleErrors: {},
  drumStarts: { kick: 0, closed_hat: 0, pedal_hat: 0, open_hat: 0 },
  openHatVoices: new Set(),
  metronomeBuffers: {},
  metronomeBuffersPromise: null,
  metronomeSampleErrors: {},
  layerGains: [],
  layerPeaks: [],
  sampleErrors: [],
  snareStarts: 0,
  lastSnareError: null,
  lastMetronomeError: null,
  voices: new Set(),
  scheduledVoices: new Set(),
  raf: 0,
  generation: 0,
  state: 'locked',
  activeRun: null,
  lastBeat: 0,
  // Continuous adaptive attempts (issue 127): how many successor attempts
  // adopted the running transport, and a bounded log of the run grid's
  // scheduled clicks for the boundary-continuity diagnostics channel.
  continuationAdoptions: 0,
  clickLog: [],
  referenceLog: [],
  preload() {
    this.state = 'loading';
    this.raw ??= Tone.getContext().rawContext;
    // Tone 15 wraps the native AudioContext with standardized-audio-context,
    // which exposes currentTime but omits the output timestamp and latency.
    // Limit access to the pinned wrapper's backing context to this adapter.
    this.outputContext ??= this.raw._nativeAudioContext ?? this.raw;
    if (!this.master) {
      this.master = this.raw.createGain();
      this.master.gain.value = 0.84;
      this.snareGain = this.raw.createGain();
      this.snareGain.gain.value = 0.72;
      this.clickGain = this.raw.createGain();
      this.clickGain.gain.value = 1.08;
      const limiter = this.raw.createDynamicsCompressor();
      limiter.threshold.value = -3;
      limiter.ratio.value = 12;
      this.snareGain.connect(this.master);
      this.clickGain.connect(this.master);
      this.master.connect(limiter);
      limiter.connect(this.raw.destination);
    }
    if (!this.buffersPromise) {
      // PCM WAV avoids the optional AAC decoder used by several embedded Web
      // MIDI browsers while preserving the same four acoustic recordings.
      const urls = [
        'audio/snare-soft.wav',
        'audio/snare-medium.wav',
        'audio/snare-hard.wav',
        'audio/snare-accent.wav',
      ].map(publicAsset);
      // Sample loading must never hold the audio context or practice transport
      // hostage. Some Web MIDI wrapper browsers expose Web Audio but leave audio
      // decodeAudioData pending forever. Until an acoustic layer has decoded,
      // snare monitoring stays silent rather than substituting a generated sound.
      this.buffersPromise = Promise.all(
        urls.map(async (url, index) => {
          try {
            const response = await fetch(url);
            if (!response.ok) throw new Error(String(response.status));
            const buffer = await this.raw.decodeAudioData(await response.arrayBuffer());
            let peak = 0;
            for (let channel = 0; channel < buffer.numberOfChannels; channel++) {
              const data = buffer.getChannelData(channel);
              for (let sample = 0; sample < data.length; sample++) peak = Math.max(peak, Math.abs(data[sample]));
            }
            // The source recordings vary by almost 28 dB. Normalise their
            // transients after decoding so velocity changes timbre/dynamics
            // without making a successfully triggered layer sound missing.
            if (!Number.isFinite(peak) || peak < 0.00001) throw new Error('Decoded sample is silent');
            this.layerPeaks[index] = peak;
            this.layerGains[index] = peak > 0 ? Math.min(24, Math.max(0.5, 0.32 / peak)) : 1;
            this.buffers[index] = buffer;
            return buffer;
          } catch (error) {
            this.sampleErrors[index] = audioErrorMessage(error);
            return null;
          }
        }),
      ).then((buffers) => {
        this.buffers = buffers;
        this.updateSampleState();
        return buffers;
      });
    }
    if (!this.metronomeBuffersPromise) {
      const entries = Object.entries(metronomeSampleFiles).flatMap(([, layers]) =>
        Object.values(layers).map((path) => ({ name: metronomeSampleName(path), url: publicAsset(path) })),
      );
      this.metronomeBuffersPromise = Promise.all(
        entries.map(async ({ name, url }) => {
          try {
            const response = await fetch(url);
            if (!response.ok) throw new Error(String(response.status));
            const buffer = await this.raw.decodeAudioData(await response.arrayBuffer());
            let peak = 0;
            for (let channel = 0; channel < buffer.numberOfChannels; channel++) {
              const data = buffer.getChannelData(channel);
              for (let sample = 0; sample < data.length; sample++) peak = Math.max(peak, Math.abs(data[sample]));
            }
            if (!Number.isFinite(peak) || peak < 0.00001) throw new Error('Decoded sample is silent');
            return { name, buffer };
          } catch (error) {
            this.metronomeSampleErrors[name] = audioErrorMessage(error);
            return { name, buffer: null };
          }
        }),
      ).then((entries) => {
        this.metronomeBuffers = Object.fromEntries(entries.map(({ name, buffer }) => [name, buffer]));
        this.updateSampleState();
        return this.metronomeBuffers;
      });
    }
    if (!this.drumBuffersPromise) {
      this.drumBuffersPromise = Promise.all(
        Object.entries(drumLayerFiles).map(async ([name, paths]) => {
          const layers = await Promise.all(
            paths.map(async (path) => {
              try {
                const response = await fetch(publicAsset(path));
                if (!response.ok) throw new Error(String(response.status));
                return await this.raw.decodeAudioData(await response.arrayBuffer());
              } catch (error) {
                (this.drumSampleErrors[name] ??= []).push(audioErrorMessage(error));
                return null;
              }
            }),
          );
          return [name, layers];
        }),
      ).then((entries) => {
        this.drumBuffers = Object.fromEntries(entries);
        this.updateSampleState();
        return this.drumBuffers;
      });
    }
    return Promise.all([this.buffersPromise, this.metronomeBuffersPromise, this.drumBuffersPromise]);
  },
  updateSampleState() {
    const drumsReady =
        this.buffers.some(Boolean) || Object.values(this.drumBuffers).some((layers) => layers?.some(Boolean)),
      metronomeReady = Object.values(this.metronomeBuffers).some(Boolean);
    this.state = drumsReady || metronomeReady ? 'ready' : 'unavailable';
  },
  async waitForMetronome(timbre) {
    const layers = metronomeSampleFiles[timbre];
    if (!layers) throw new Error(`Unknown metronome preset: ${timbre}`);
    await this.metronomeBuffersPromise;
    const missing = Object.entries(layers).filter(([, path]) => !this.metronomeBuffers[metronomeSampleName(path)]);
    if (missing.length) {
      const details = missing
        .map(
          ([, path]) =>
            `${metronomeSampleName(path)}: ${this.metronomeSampleErrors[metronomeSampleName(path)] || 'sample unavailable'}`,
        )
        .join('; ');
      throw new Error(`Unable to load metronome samples (${details})`);
    }
    return true;
  },
  async ensure() {
    // Start/resume the context immediately while the Connect click still has
    // mobile browser user activation. MIDI permission UI may otherwise consume
    // that activation before the asynchronous sample decode has completed.
    const startPromise = Tone.start();
    this.preload();
    try {
      await startPromise;
    } catch (error) {
      this.state = 'locked';
      this.lastSnareError = audioErrorMessage(error);
      throw error;
    }
    if (this.buffers.length || Object.keys(this.drumBuffers).length || Object.keys(this.metronomeBuffers).length)
      this.updateSampleState();
    return {
      state: this.state,
      sampleLayers: this.buffers.filter(Boolean).length,
      drumSampleCount: Object.values(this.drumBuffers).filter((layers) => layers?.some(Boolean)).length,
      drumLayerCount: Object.values(this.drumBuffers).reduce(
        (sum, layers) => sum + (layers?.filter(Boolean).length ?? 0),
        0,
      ),
      metronomeSampleCount: Object.values(this.metronomeBuffers).filter(Boolean).length,
    };
  },
  // Both projections use the same output-clock correlation. A fresh device
  // timestamp can trail the rendering clock by hundreds of milliseconds.
  // The last correlation source and its residual against the context-time
  // fallback are recorded for the playhead-projection diagnostic; assignments
  // only, so normal playback pays nothing beyond two field writes.
  outputTime(now) {
    const context = this.outputContext,
      time = context.getOutputTimestamp?.();
    const fallback = context.currentTime - (context.outputLatency || 0);
    if (
      time &&
      time.performanceTime > 0 &&
      Number.isFinite(time.contextTime) &&
      time.contextTime >= 0 &&
      Math.abs(now - time.performanceTime) < 1000
    ) {
      const correlated = time.contextTime + (now - time.performanceTime) / 1000;
      this.lastOutputSource = 'correlated';
      this.lastOutputResidualMs = (correlated - fallback) * 1000;
      return correlated;
    }
    this.lastOutputSource = 'fallback';
    this.lastOutputResidualMs = Number.NaN;
    return fallback;
  },
  perfAt(audioTime) {
    const now = performance.now();
    return now + (audioTime - this.outputTime(now)) * 1000;
  },
  playSnare(velocity = 105, when = null, articulation = 'center') {
    const profileStart = performanceProfile.enabled ? performance.now() : 0;
    if (!this.raw || this.raw.state !== 'running') {
      this.state = 'locked';
      return false;
    }
    if (Number(velocity) <= 0) return false;
    const time = when ?? this.raw.currentTime,
      scheduled = time > this.raw.currentTime + 0.001,
      response = velocityGain(velocity);
    const layers = velocityLayers(velocity).filter((layer) => this.buffers[layer.index]);
    let started = 0;
    if (layers.length) {
      for (const layer of layers) {
        try {
          const source = this.raw.createBufferSource(),
            gain = this.raw.createGain();
          source.buffer = this.buffers[layer.index];
          const articulationRate = articulation === 'rim' ? 1.16 : articulation === 'snare_wires_off' ? 0.88 : 1;
          const articulationGain = articulation === 'rim' ? 0.82 : articulation === 'snare_wires_off' ? 0.72 : 1;
          source.playbackRate.value = articulationRate * (0.99 + Math.random() * 0.02);
          gain.gain.value = (this.layerGains[layer.index] || 1) * response * layer.weight * articulationGain;
          source.connect(gain);
          gain.connect(this.snareGain);
          this.voices.add(source);
          source.onended = () => {
            this.voices.delete(source);
            this.scheduledVoices.delete(source);
            source.disconnect();
            gain.disconnect();
          };
          if (scheduled) this.scheduledVoices.add(source);
          source.start(time);
          started++;
        } catch (error) {
          this.lastSnareError = audioErrorMessage(error);
        }
      }
    }
    this.snareStarts += started;
    performanceProfile.record('audio_scheduling_ms', performance.now() - profileStart);
    return started > 0;
  },
  monitorSnare(velocity = 105) {
    if (Number(velocity) <= 0) return false;
    if (this.playSnare(velocity)) return true;
    // The context is already available, so a false result here only means the
    // acoustic layer is still loading or unavailable. Do not ask Tone to unlock
    // again for every hit while preloading is in flight.
    if (this.raw?.state === 'running') return true;
    // A permission sheet, screen rotation or mobile power policy can suspend a
    // previously unlocked context. The Connect gesture has already authorised
    // audio, so make the sample graph ready for the next physical strike.
    // Auto-reconnected MIDI devices can deliver a hit before the user has
    // opened the connection panel. Create/resume the graph without replacing
    // that first strike with a generated sound.
    this.ensure()
      .then(() => this.playSnare(velocity))
      .catch((error) => {
        this.lastSnareError = audioErrorMessage(error);
      });
    return true;
  },
  chokeOpenHat(when = null) {
    const time = when ?? this.raw?.currentTime ?? 0;
    for (const source of this.openHatVoices) {
      try {
        source.stop(Math.max(time, this.raw?.currentTime ?? time) + 0.012);
      } catch {
        /* A voice that has already ended is harmless. */
      }
    }
  },
  playDrum(instrument = 'snare', articulation = 'unspecified', velocity = 105, when = null) {
    if (instrument === 'snare') return this.playSnare(velocity, when, articulation);
    const canonical = instrument;
    if (!Object.hasOwn(drumLayerFiles, canonical)) return false;
    if (!this.raw || this.raw.state !== 'running' || Number(velocity) <= 0) return false;
    const time = when ?? this.raw.currentTime;
    // A pedal strike closes the hats exactly like a closed-hat strike.
    if (
      canonical === 'closed_hat' ||
      canonical === 'pedal_hat' ||
      articulation === 'closed' ||
      articulation === 'pedal'
    )
      this.chokeOpenHat(time);
    const layers = this.drumBuffers[canonical];
    if (!layers?.some(Boolean)) return false;
    // The four-zone cosine blend as the snare interpolates timbre and gain
    // across the acoustic velocity layers.
    const blend =
      layers.length === 1 ? [{ index: 0, weight: 1 }] : velocityLayers(velocity).filter((layer) => layers[layer.index]);
    let started = 0;
    try {
      for (const layer of blend) {
        if (!layers[layer.index]) continue;
        const source = this.raw.createBufferSource(),
          gain = this.raw.createGain(),
          scheduled = time > this.raw.currentTime + 0.001;
        source.buffer = layers[layer.index];
        source.playbackRate.value = 0.99 + Math.random() * 0.02;
        gain.gain.value = velocityGain(velocity) * (canonical === 'kick' ? 1.15 : 0.82) * layer.weight;
        source.connect(gain);
        gain.connect(this.snareGain);
        this.voices.add(source);
        if (scheduled) this.scheduledVoices.add(source);
        if (canonical === 'open_hat') this.openHatVoices.add(source);
        source.onended = () => {
          this.voices.delete(source);
          this.scheduledVoices.delete(source);
          this.openHatVoices.delete(source);
          source.disconnect();
          gain.disconnect();
        };
        source.start(time);
        started++;
      }
    } catch (error) {
      this.lastSnareError = audioErrorMessage(error);
      return false;
    }
    if (!started) return false;
    this.drumStarts[canonical] = (this.drumStarts[canonical] ?? 0) + 1;
    return true;
  },
  monitorDrum(instrument = 'snare', articulation = 'unspecified', velocity = 105) {
    if (Number(velocity) <= 0) return false;
    if (this.playDrum(instrument, articulation, velocity)) return true;
    if (this.raw?.state === 'running') return true;
    this.ensure()
      .then(() => this.playDrum(instrument, articulation, velocity))
      .catch((error) => {
        this.lastSnareError = audioErrorMessage(error);
      });
    return true;
  },
  setClickMix(mix) {
    this.clickMix = normaliseClickMix(mix);
  },
  setBeatPattern(codes) {
    this.beatPattern = typeof codes === 'string' ? codes : '';
  },
  // The launch supplies the frozen gap cycle for click scheduling and the
  // visual presentation. Live feedback suppression is classified Rust-side
  // (`LiveJudgement.suppressed`) by the attempt that produced each
  // judgement, so the browser holds no feedback context to re-label.
  setGap(gap) {
    this.gap = normaliseGap(gap);
  },
  click(time, accent = false, timbre = 'woodblock', sink = null, level = 1) {
    const profileStart = performanceProfile.enabled ? performance.now() : 0;
    const samplePath = metronomeSampleFiles[timbre]?.[accent ? 'accent' : 'regular'];
    const sampleName = samplePath ? metronomeSampleName(samplePath) : `${timbre}-${accent ? 'accent' : 'regular'}`;
    const buffer = this.metronomeBuffers[sampleName];
    if (!buffer) {
      this.lastMetronomeError = `Missing decoded sample: ${sampleName}`;
      return false;
    }
    // One per-voice gain carries the resolved mix level; the single master
    // clickGain still owns the metronome volume, so levels never stack. The
    // default full level connects directly and allocates nothing.
    const resolved = Math.min(1, Math.max(0, Number.isFinite(level) ? level : 1));
    let voiceGain = null;
    try {
      const source = this.raw.createBufferSource();
      source.buffer = buffer;
      if (resolved === 1) {
        source.connect(this.clickGain);
      } else {
        voiceGain = this.raw.createGain();
        voiceGain.gain.value = resolved;
        source.connect(voiceGain);
        voiceGain.connect(this.clickGain);
      }
      source.onended = () => {
        this.voices.delete(source);
        this.scheduledVoices.delete(source);
        sink?.delete(source);
        source.disconnect();
        voiceGain?.disconnect();
      };
      this.voices.add(source);
      if (sink) sink.add(source);
      if (time > this.raw.currentTime + 0.001) this.scheduledVoices.add(source);
      source.start(time);
      performanceProfile.record('metronome_audio_scheduling_ms', performance.now() - profileStart);
      return true;
    } catch (error) {
      // A failed start never fires onended, so release the gain here.
      voiceGain?.disconnect();
      this.lastMetronomeError = audioErrorMessage(error);
      performanceProfile.record('metronome_audio_scheduling_ms', performance.now() - profileStart);
      return false;
    }
  },
  // `freezeMetronome` keeps the metronome's visual beat position for a pause:
  // the currently illuminated beat light stays lit (frozen), while an explicit
  // stop, restart or completion still clears the indicator as before.
  stop(freezeMetronome = false) {
    // Settle any dispatched scoring tick before invalidating the run, so
    // pause, stop and completion never drop scoring state or feedback.
    flushPendingTick();
    if (this.activeRun) {
      this.lastBeat = audibleBeat(this.activeRun);
      if (presentation.isActive()) presentation.position(this.lastBeat, Tone.getTransport().bpm.value);
    }
    this.generation++;
    cancelAnimationFrame(this.raf);
    this.raf = 0;
    playheadDebug.pause();
    // Stop the old clock at the current audio time, not Tone.now() (which is
    // in the future). Otherwise an output-time read sees the previous run
    // through the look-ahead window during a restart or bar retry.
    const transport = Tone.getTransport();
    transport.stop(this.raw?.currentTime ?? Tone.immediate());
    transport.cancel(0);
    transport.seconds = 0;
    for (const source of this.scheduledVoices) {
      try {
        source.stop();
      } catch (error) {
        this.lastSnareError = audioErrorMessage(error);
      }
    }
    this.scheduledVoices.clear();
    this.activeRun = null;
    if (freezeMetronome) visualMetronome.freeze();
    else visualMetronome.stop();
    this.referenceLog.length = 0;
  },
  setTempo(bpm) {
    const requested = Math.max(30, Math.min(250, Number(bpm) || 60)),
      run = this.activeRun;
    if (!run) return false;
    run.tempoScale = requested / run.sourceBpm;
    const transport = Tone.getTransport(),
      elapsed = elapsedTransportBeats(run, performance.now());
    const rawBeat = run.offset + elapsed - run.countBeats,
      exerciseBeat = Math.max(run.offset, rawBeat);
    const value = tempoAtBeat(exerciseBeat, run.tempoMap, run.sourceBpm) * run.tempoScale;
    // The transport applies the new tempo one look-ahead into the future.
    // Measure the remaining count on the transport's own axis at that
    // effective time: the interval between the audible instant and the change
    // still elapses at the old tempo, so projecting from performance.now()
    // would place the first practice beat early by that interval's share of
    // the tempo difference.
    const changeTime = Tone.now();
    // Pre-practice is the transport's progress, not the clamped exercise beat:
    // a selection that starts after bar 0 keeps `rawBeat >= 0` throughout its
    // count-in even though the first practice beat has not sounded yet.
    const originAudioTime = countInOriginNeedsReprojection({
      elapsedBeats: elapsed,
      countBeats: run.countBeats,
      adopted: run.adopted,
    })
      ? countInOriginAudioTime({
          changeTime,
          transportBeatsAtChange: transport.getTicksAtTime(changeTime) / transport.PPQ,
          countBeats: run.countBeats,
          bpm: value,
        })
      : null;
    transport.bpm.setValueAtTime(value, changeTime);
    if (originAudioTime !== null) {
      // Project that beat through the output clock (the same correlation the
      // transport advances on) instead of mixing a wall-clock read with
      // musical seconds: `originAudioTime` stays the authoritative audio
      // target, so a later origin reconciliation cannot rebase against a value
      // that no longer describes it.
      run.originAudioTime = originAudioTime;
      run.runPerformance = this.perfAt(originAudioTime);
      if (this.lastOutputSource === 'correlated') run.originProvisional = false;
    }
    playheadDebug.setTempo(requested);
    return true;
  },
  async start(options, onFrame, onDone, onHandoff) {
    // Continuous adaptive attempts (issue 127): a successor attempt is
    // launched INTO the still-running transport slightly before the previous
    // attempt's musical boundary (the handoff below), so the successor's
    // first downbeat is scheduled before the transport dispatches it and
    // lands exactly on the boundary - no extra silence, count-in, transport
    // restart or frozen playhead. Adoption only continues the clock, while
    // the relaunching caller supplies the successor's own content options.
    // Scoring finalisation is deliberately decoupled: the previous attempt's
    // ledger is closed at the handoff, before the boundary (see the Rust
    // side), so playback scheduling never waits for a scoring tail.
    // The caller's current mix is authoritative for a new run; live slider
    // changes then reach the scheduler through setClickMix.
    if (options.clickMix) this.setClickMix(options.clickMix);
    if (options.beatPattern !== undefined) this.setBeatPattern(options.beatPattern);
    // D5: the launch's gap cycle is frozen for the attempt, exactly like the
    // count-in configuration; changing it applies on the next start.
    if (options.gap !== undefined) this.setGap(options.gap);
    const previousRun = this.activeRun;
    let adopt = null;
    if (
      options.continuation &&
      previousRun &&
      !previousRun.superseded &&
      Tone.getTransport().state === 'started' &&
      Number.isFinite(previousRun.boundaryPerf) &&
      previousRun.boundaryPerf > 0
    ) {
      const boundaryBeats = previousRun.boundaryBeats;
      if (Number.isFinite(boundaryBeats) && boundaryBeats > 0)
        adopt = { boundaryBeats, boundaryPerf: previousRun.boundaryPerf, transportStart: previousRun.transportStart };
    }
    // Invalidate the current run before audio decoding. A Stop/Restart action
    // while ensure() is pending increments generation again, preventing this
    // asynchronous start from reviving a session the user already stopped.
    if (!adopt) this.stop();
    const generation = this.generation;
    try {
      await this.ensure();
      if (generation !== this.generation) return { cancelled: true, state: this.state };
      if (options.metronome) await this.waitForMetronome(options.timbre || 'woodblock');
    } catch (error) {
      if (generation !== this.generation) return { cancelled: true, state: this.state };
      // The adopted clock would otherwise keep running (and clicking) after
      // the failed successor launch.
      if (adopt) this.stop();
      throw error;
    }
    if (generation !== this.generation) return { cancelled: true, state: this.state };
    const transport = Tone.getTransport(),
      tempoMap = (options.tempoMap || []).slice().sort((a, b) => a.beat - b.beat),
      sourceBpm = options.sourceBpm || options.bpm,
      tempoScale = options.bpm / sourceBpm,
      offset = options.offsetBeat || 0,
      initialBpm = tempoAtBeat(offset, tempoMap, sourceBpm) * tempoScale;
    let countBeats = Math.max(
      0,
      Number.isFinite(Number(options.countInBeats))
        ? Number(options.countInBeats)
        : Number(options.countInBars || 0) * options.meter,
    );
    let transportStart = null,
      runPerformance = null,
      originAudioTime = null,
      originProvisional = false;
    if (adopt) {
      // The successor's beat axis is pinned to the adopted transport: its
      // "count" is the transport's elapsed beats at the boundary, so
      // beat = offset + elapsed - countBeats places the successor's first
      // beat exactly on the boundary. This is a mapping, not an audible
      // count-in; no count-in clicks are scheduled for an adopted run.
      countBeats = adopt.boundaryBeats;
      transportStart = adopt.transportStart;
      runPerformance = adopt.boundaryPerf;
      this.continuationAdoptions++;
    }
    const remaining = Math.max(0, options.totalBeats - offset),
      scoringTailBeats = Math.max(0, Number(options.scoringTailBeats) || 0);
    const countInSeconds = (countBeats * 60) / initialBpm,
      subdivision = Math.max(1, options.subdivision || 1);
    const referenceNotes = (options.referenceNotes || []).filter(
      (note) =>
        Number.isFinite(Number(note.beat)) &&
        Number(note.beat) >= offset - 0.000001 &&
        Number(note.beat) < options.totalBeats - 0.000001 &&
        Number(note.velocity) > 0,
    );
    this.activeRun = {
      tempoMap,
      sourceBpm,
      tempoScale,
      offset,
      countBeats,
      totalBeats: options.totalBeats,
      runPerformance: 0,
      referenceNoteCount: referenceNotes.length,
      metronome: options.metronome,
      timbre: options.timbre,
      boundaryBeats: countBeats + remaining,
      boundaryPerf: 0,
      superseded: false,
      handoffFired: false,
      handoffMarginBeats: 0,
      adoptTail: 0,
      tempoSegments: [],
      originAudioTime: null,
      originProvisional: false,
      originSource: adopt ? 'adopted' : null,
      adopted: Boolean(adopt),
      originCorrectionMs: 0,
      originCorrectionResidualMs: Number.NaN,
      // Frozen per-attempt gap state (D5): the cycle this attempt scheduled
      // with, kept so the diagnostics snapshot describes the actual run.
      gap: this.gap,
    };
    if (adopt) this.activeRun.adoptTail = Math.max(0, previousRun.totalBeats - previousRun.offset);
    transport.timeSignature = options.meter;
    // Establish the scheduled clock start before content scheduling so the
    // boundary's audio time (and every diagnostic schedule entry) can be
    // anchored to the same clock. Tone starts at Tone.now(), not
    // raw.currentTime; schedule setup may itself take several frames on a
    // dense exercise. A warm retry/resume already has audio buffered to the
    // output; count that delay towards look-ahead, retaining at least one
    // scheduler interval.
    if (!adopt) {
      const clock = Tone.getContext();
      transportStart = options.immediate
        ? Math.max(this.raw.currentTime + clock.updateInterval, this.outputTime(performance.now()) + clock.lookAhead)
        : Tone.now();
      // The first practice beat's audio time. The origin (performance time of
      // that beat) is projected from it below and, if the output-clock
      // correlation is not yet usable, reconciled once it becomes usable.
      originAudioTime = transportStart + countInSeconds;
      runPerformance = this.perfAt(originAudioTime);
      // getOutputTimestamp() is unusable for the first ~20 ms after the audio
      // context starts rendering, so perfAt() falls back to
      // currentTime - outputLatency. When output latency is not established
      // yet (the measured cold-start case) that projection misses it and the
      // correlation the playhead later uses, biasing every expected note early
      // (issue 347 F1). Mark only that origin provisional; the frame loop
      // re-projects it exactly once from the usable correlation. A fallback
      // that already knows the output latency is left alone: re-projecting it
      // would fold audio-clock startup lag into the scoring grid.
      originProvisional = this.lastOutputSource !== 'correlated' && !(this.outputContext?.outputLatency > 0);
      transport.bpm.value = initialBpm;
      // Record provenance after pinning (the run object above predates it).
      this.activeRun.originAudioTime = originAudioTime;
      this.activeRun.originProvisional = originProvisional;
      this.activeRun.originSource = originProvisional ? 'fallback' : 'correlated';
    }
    this.activeRun.tempoSegments = adopt
      ? previousRun.tempoSegments.concat([{ beat: adopt.boundaryBeats, bpm: initialBpm }])
      : [{ beat: 0, bpm: initialBpm }];
    // The exact audio/performance time of this attempt's musical boundary,
    // anchored to the scheduled clock instead of sampled when the boundary
    // has already passed: the successor attempt launched at the handoff uses
    // it as its scoring origin and beat mapping (issue 127).
    const boundaryAudioTime =
      transportStart + transportSecondsAtBeat(this.activeRun.boundaryBeats, this.activeRun.tempoSegments);
    this.activeRun.boundaryPerf = this.perfAt(boundaryAudioTime);
    // An adopted run must not reset the running transport's tempo to its own
    // initial value while the previous attempt's final beats are still
    // sounding: its tempo takes effect exactly at its first downbeat - the
    // adopted boundary (countBeats) - whose scheduled audio time comes from
    // the same segment story as this run's own boundary below. Scheduling at
    // this run's END instead would let the previous attempt's tempo run one
    // bar into this attempt, shifting every later boundary's scheduled time
    // away from the audible grid.
    if (adopt)
      transport.bpm.setValueAtTime(
        initialBpm,
        transportStart + transportSecondsAtBeat(countBeats, this.activeRun.tempoSegments),
      );
    for (const change of tempoMap) {
      if (change.beat <= offset) continue;
      const at = countBeats + change.beat - offset;
      this.activeRun.tempoSegments.push({ beat: at, bpm: change.bpm * tempoScale });
      const position = transportPositionAtBeat(at, options.meter);
      transport.scheduleOnce((time) => {
        if (generation === this.generation)
          this.activeRun && transport.bpm.setValueAtTime(change.bpm * this.activeRun.tempoScale, time);
      }, position);
    }
    for (const note of referenceNotes) {
      const at = countBeats + Number(note.beat) - offset;
      if (this.referenceLog.length >= 512) this.referenceLog.shift();
      this.referenceLog.push({
        performanceTime: this.perfAt(transportStart + transportSecondsAtBeat(at, this.activeRun.tempoSegments)),
        beat: Number(note.beat),
        instrument: note.instrument ?? 'snare',
      });
      const position = transportPositionAtBeat(at, options.meter);
      transport.scheduleOnce((time) => {
        if (generation === this.generation)
          this.playDrum(
            note.instrument ?? 'snare',
            note.articulation ?? 'unspecified',
            Math.max(1, Math.min(127, Math.round(Number(note.velocity) || 1))),
            time,
          );
      }, position);
    }
    // The transport remains alive for the scoring late-delivery drain, but
    // that silent tail is not another musical bar and must not click. An
    // adaptive attempt (issue 127) keeps its grid audible through the musical
    // boundary so the successor attempt's first beats sound while its
    // scoring decision is still draining; the adopted successor clears this
    // repeat before scheduling its own continuation of the same grid.
    const clickLimit = options.continuationCandidate ? countBeats + remaining + options.meter : options.totalBeats;
    // D5: executed bars are counted from the session's first bar
    // (displayRangeStart), which every attempt shape shares: a fresh start
    // and a resume keep absolute timeline positions, so the count is the
    // true executed bar. Relaunches that reuse a bar-aligned start (repeat
    // retries at segment_start, continuous chunks at range_start) would
    // restart the count, so the launch carries their completed musical bars
    // as barOrigin and gapPhase shifts by it in one place. An adopted
    // continuation begins its own range at the boundary and restarts the
    // cycle there by design (its first bar is audible, keeping the seam safe).
    const gapAnchor = Number(options.displayRangeStart) || 0;
    const scheduleClick = (time, countIn = false) => {
      if (generation !== this.generation) return;
      const transportBeat = transport.getTicksAtTime(time) / transport.PPQ;
      // Micro-round tick and float noise only. Snapping to the click grid would
      // move a 3/8 downbeat at 1.5 to 2 and misread its bar position.
      const preciseBeat =
        Math.round((countIn ? transportBeat - countBeats : offset + transportBeat - countBeats) * 1e6) / 1e6;
      if (!countIn && (preciseBeat < offset - 0.000001 || preciseBeat >= clickLimit - 0.000001)) return;
      const clickPerformance = this.perfAt(time);
      // Bar-local slot arithmetic (issue 781): a bar need not be a whole
      // number of quarter notes, so a global step modulo the bar length
      // mislabels a mid-bar click. Localise the step from the exact bar start
      // and log the reconstructed grid beat, so fractions stay exact
      // (a triplet is 1/3, not 0.333333) without rounding 1.5 up.
      let beat, barAccent, position, beatIndex;
      if (countIn) {
        const beatStep = Math.round((transportBeat - countBeats) * subdivision);
        beat = beatStep / subdivision;
        const barSteps = options.meter * subdivision;
        const stepInBar = ((beatStep % barSteps) + barSteps) % barSteps;
        barAccent = stepInBar === 0;
        // The selected grid defines one position per click; the beat pattern
        // owns the main beat it belongs to and the mix resolves exactly one
        // level for it (mute > accent > main > subdivision slot).
        position = ((beatStep % subdivision) + subdivision) % subdivision;
        beatIndex = Math.floor(stepInBar / subdivision);
      } else {
        const barStart = Math.floor(preciseBeat / options.meter + 0.000001) * options.meter;
        const localStep = Math.round((preciseBeat - barStart) * subdivision);
        beat = barStart + localStep / subdivision;
        barAccent = localStep === 0;
        beatIndex = Math.floor(localStep / subdivision);
        position = ((localStep % subdivision) + subdivision) % subdivision;
      }
      // Count-in is the timing reference, so the beat pattern applies to the
      // exercise grid only; the mix still controls its relative levels.
      const pattern = countIn ? '' : this.beatPattern;
      // D5 gap cycle: quiet bars scale the resolved mix level by the quiet
      // volume (fully silent at zero) while the click stays on the grid, so
      // scheduling, the light sequence and scoring evidence are untouched.
      // Count-in beats project before the exercise axis and never enter the
      // cycle: the count-in remains the normal timing reference.
      const gapBar = countIn ? null : executedBarOf(beat, gapAnchor, options.meter);
      // The gap bar is a timeline index; gapPhase applies the carried
      // executed-bar origin internally, so the shift is applied in one place.
      const gapQuiet = gapBar != null && gapPhase(this.gap, gapBar) === 'quiet';
      const gapScale = gapClickScale(this.gap, gapBar);
      const level = clickLevel(this.clickMix, position, barAccent, beatIndex, pattern) * gapScale;
      const accented = clickAccented(position, barAccent, beatIndex, pattern);
      if (this.clickLog.length >= 64) this.clickLog.shift();
      this.clickLog.push({ performanceTime: clickPerformance, beat, level, accented, quiet: gapQuiet });
      if (gapQuiet && this.gap.hideVisual) {
        // The quiet bar hides its visual timing reference. The release is
        // scheduled on the quiet bar's downbeat so the lit indicator turns
        // off exactly when the click goes quiet, and the per-step arming
        // (which would reveal the pulse) is skipped for the whole bar.
        if (barAccent) visualMetronome.release(clickPerformance);
      } else visualMetronome.schedule(clickPerformance, beat, options.meter, subdivision);
      if (options.metronome) this.click(time, accented, options.timbre, null, level);
    };
    // Count-in uses its own grid. Practice resumes on the original exercise
    // grid, so a pause between beats never redefines the downbeat or shifts
    // subsequent clicks away from the written notes. An adopted run has no
    // count-in: its count is the adopted transport's elapsed beats at the
    // boundary, and its grid is a continuation of the previous attempt's.
    if (!adopt) {
      const firstCountStep = Math.ceil(-countBeats * subdivision - 0.000001);
      for (let step = firstCountStep; step < 0; step++) {
        const position = transportPositionAtBeat(countBeats + step / subdivision, options.meter);
        transport.scheduleOnce((time) => scheduleClick(time, true), position);
      }
    }
    // Adaptive handoff (issue 127): slightly before this attempt's musical
    // boundary, hand the still-running transport to the successor attempt so
    // its first downbeat is scheduled before the transport dispatches it.
    // The margin covers Tone's look-ahead dispatch plus the successor's
    // launch work, and the transport callback backstops the rAF trigger when
    // animation frames stall. The Rust side closes the previous attempt's
    // scoring ledger at this handoff and launches the successor.
    if (options.continuationCandidate && onHandoff) {
      const boundaryBpm = tempoAtBeat(offset + remaining - 0.000001, tempoMap, sourceBpm) * tempoScale;
      const marginBeats = Math.max(
        Math.min((260 * boundaryBpm) / 60000, options.meter * 0.75, remaining * 0.5),
        (Tone.getContext().lookAhead * boundaryBpm) / 60 + 0.06,
      );
      this.activeRun.handoffMarginBeats = marginBeats;
      transport.scheduleOnce(
        () => {
          if (generation !== this.generation) return;
          const run = this.activeRun;
          if (!run || run.handoffFired) return;
          run.handoffFired = true;
          onHandoff();
        },
        transportPositionAtBeat(countBeats + remaining - marginBeats, options.meter),
      );
    }
    const practiceStep = Math.ceil(offset * subdivision);
    // The adopted successor starts its grid at this attempt's first beat.
    // The outgoing attempt's grid ends exactly at the boundary, so nothing is
    // scheduled twice and no seam step is skipped. Starting beyond the
    // look-ahead window used to be necessary when a repeating cue scheduled
    // past the boundary; the per-step grid does not.
    const firstPracticeBeat = countBeats + practiceStep / subdivision - offset;
    // The repeat's first occurrence is dispatched by Tone's main-thread tick
    // walk. A busy frame (slow runner, GC pause) can let that walk begin only
    // after the step's scheduled time has passed, and Tone then advances the
    // repeat past the missed occurrence: the resumed grid silently starts one
    // step late and the boundary step's accent - the pattern the paused state
    // displays, and what the resume replays - never sounds. Schedule that
    // first grid step directly on the Web Audio timeline instead, and let the
    // repeat continue from the following step. The direct click is immune to
    // main-thread dispatch latency because the audio timeline plays it on
    // time; its beat, log entry and visual scheduling stay identical to the
    // repeat path's.
    const firstStepTime = transportStart + transportSecondsAtBeat(firstPracticeBeat, this.activeRun.tempoSegments);
    const firstStep = Math.round((offset + firstPracticeBeat - countBeats) * subdivision);
    const firstStepBeat = firstStep / subdivision;
    // A non-adopted start is always in the future and an adopted step is
    // beyond the look-ahead horizon; the time guard merely keeps a corrupt
    // clock from scheduling into the past (the repeat below still covers the
    // grid from the next step).
    if (
      firstStepTime >= this.raw.currentTime - 0.001 &&
      firstStepBeat >= offset - 0.000001 &&
      firstStepBeat < clickLimit - 0.000001
    ) {
      const clickPerformance = this.perfAt(firstStepTime);
      const firstBarSteps = options.meter * subdivision;
      const firstStepInBar = ((firstStep % firstBarSteps) + firstBarSteps) % firstBarSteps;
      const firstAccent = firstStepInBar === 0;
      const firstPosition = ((firstStep % subdivision) + subdivision) % subdivision;
      const firstBeatIndex = Math.floor(firstStepInBar / subdivision);
      // A resumed run can open inside a quiet bar (the cycle continues from
      // the bar it paused in), so the pre-scheduled first step applies the
      // same gap scale and visual decision as the repeat path.
      const firstGapBar = executedBarOf(firstStepBeat, gapAnchor, options.meter);
      const firstGapQuiet = firstGapBar != null && gapPhase(this.gap, firstGapBar) === 'quiet';
      const firstGapScale = gapClickScale(this.gap, firstGapBar);
      const firstLevel =
        clickLevel(this.clickMix, firstPosition, firstAccent, firstBeatIndex, this.beatPattern) * firstGapScale;
      const firstAccented = clickAccented(firstPosition, firstAccent, firstBeatIndex, this.beatPattern);
      if (this.clickLog.length >= 64) this.clickLog.shift();
      this.clickLog.push({
        performanceTime: clickPerformance,
        beat: firstStepBeat,
        level: firstLevel,
        accented: firstAccented,
        quiet: firstGapQuiet,
      });
      // Each beat dot re-uses ONE WAAPI animation for its lit and unlit
      // highlight transitions, so per-dot arms must arrive in chronological
      // order - the pending transition is always that dot's next event. With a
      // count-in, the audible first grid step is pre-scheduled here, before
      // the transport has dispatched any count-in click: arming its visuals
      // now would write the downbeat dot's lit transition FIRST, and the
      // count-in's later arms for the same dot (its downbeat, then the
      // hand-off to the next dot) would arrive afterwards and re-seek that
      // dot's animation away - erasing the pre-armed first-bar highlight. The
      // reported bug was exactly that: the accented first beat of the first
      // exercise bar never lit, while later downbeats did. Dispatch the arm
      // from the transport at the first practice beat instead, after every
      // count-in arm, and keep the direct pre-arm only where no count-in grid
      // (including an adopted boundary) precedes it.
      const firstStepArm = (performanceTime) => {
        if (firstGapQuiet && this.gap.hideVisual) visualMetronome.release(performanceTime);
        else visualMetronome.schedule(performanceTime, firstStepBeat, options.meter, subdivision);
      };
      if (!adopt && countBeats > 0) {
        transport.scheduleOnce(
          (time) => {
            if (generation !== this.generation) return;
            firstStepArm(this.perfAt(time));
          },
          transportPositionAtBeat(firstPracticeBeat, options.meter),
        );
      } else firstStepArm(clickPerformance);
      if (options.metronome) this.click(firstStepTime, firstAccented, options.timbre, null, firstLevel);
    }
    // Keep only two bars of click events ahead of the transport. A whole
    // continuous run can span thousands of bars; scheduling every step at
    // launch would retain an unbounded number of Tone events and closures.
    // Each bar uses its exact fractional grid (including 3/8 downbeats).
    const firstBeat = firstPracticeBeat + offset - countBeats;
    const gridFrom = firstBeat + 1 / subdivision;
    const gridTo = Math.min(clickLimit, offset + remaining, options.totalBeats);
    const scheduleBar = (barStart) => {
      for (const beat of clickGridBeats(
        options.meter,
        subdivision,
        Math.max(gridFrom, barStart),
        Math.min(gridTo, barStart + options.meter),
      )) {
        const position = transportPositionAtBeat(beat - offset + countBeats, options.meter);
        transport.scheduleOnce((time) => {
          if (generation === this.generation) scheduleClick(time);
        }, position);
      }
    };
    const firstBar = Math.floor(gridFrom / options.meter + 0.000001) * options.meter;
    scheduleBar(firstBar);
    scheduleBar(firstBar + options.meter);
    const replenish = (barStart) => {
      const next = barStart + options.meter;
      if (next + options.meter >= gridTo - 0.000001) return;
      transport.scheduleOnce(
        () => {
          if (generation !== this.generation) return;
          scheduleBar(next + options.meter);
          replenish(next);
        },
        transportPositionAtBeat(next - offset + countBeats, options.meter),
      );
    };
    replenish(firstBar);
    // Establish the scoring origin from the actual scheduled start (the
    // transportStart computation above, before content scheduling). An
    // adopted run keeps the continuous transport running: transportStart
    // stays the adopted clock's start and runPerformance is the boundary's
    // exact performance time, so the successor's scoring origin is one
    // boundary later than the previous attempt's - never a fresh "now".
    if (!adopt) transport.start(transportStart);
    this.activeRun.transportStart = transportStart;
    this.activeRun.runPerformance = runPerformance;
    // An adopted run's axis is negative until the boundary: the run is live
    // and capturing input slightly before its first downbeat, and the
    // display mapping below projects those beats onto the previous bar's
    // tail so the playhead never jumps or freezes at the seam.
    const initialBeat = adopt
      ? offset + transport.getTicksAtTime(this.outputTime(performance.now())) / transport.PPQ - countBeats
      : offset - countBeats;
    this.lastBeat = initialBeat;
    this.activeRun.presentedBeat = initialBeat;
    // Position the notation mirror at the run's opening beat before the first
    // animation frame. The synchronous initial Rust tick used to do this via
    // update_score; periodic ticks now deliver feedback only because they run
    // post-commit and must not reposition the playhead, so the bridge owns
    // this one deliberate pre-position (same for count-in: hidden).
    const run = this.activeRun;
    const displayBeatOf = (value) => (adopt && value < 0 ? options.totalBeats + value : value);
    updateScore(
      scoreBeatForDisplay(Math.min(displayBeatOf(initialBeat), options.totalBeats - 0.000001), offset, options),
    );
    onFrame(initialBeat, performance.now(), runPerformance, 0);
    if (presentation.isActive()) presentation.position(displayBeatOf(initialBeat), transport.bpm.value);
    // The successor has claimed the transport: stop driving the previous
    // run's visuals so the two frame loops never fight over the playhead.
    if (adopt && previousRun) previousRun.superseded = true;
    let lastStateFrame = -Infinity;
    let lastAnimationFrame = performance.now();
    const frame = (frameTimestamp) => {
      if (generation !== this.generation) return;
      if (run.superseded) return;
      // Keep the score at the exact paused position during the short audio
      // scheduling lead-in. Without the clamp, resuming visibly jumps the
      // playhead backwards before the Tone transport starts.
      const now = performance.now();
      // One authoritative transport clock, two sampling bases: scoring,
      // completion and state bookkeeping sample at callback time (real
      // elapsed time, matching hit timestamps), while the presented playhead
      // projects the same transport at the animation frame's own timestamp so
      // callback-delay jitter cannot bend the within-bar displacement.
      // A frame whose callbacks are dispatched late - a long task blocked the
      // main thread and the compositor delivered the pending frame still
      // carrying the earlier frame's timestamp - would otherwise keep
      // projecting at that stale anchor, leaving the presented playhead a
      // frame or more behind the audible beat until a later frame. On-time
      // dispatch (within one shorter-than-vsync interval) keeps the frame's
      // own timestamp; a late frame anchors at the actual callback time so
      // both views recover to the audio timeline in that same frame.
      const elapsedBeats = elapsedTransportBeats(run, now);
      // One-shot origin reconciliation (issue 347 F1): the scoring origin was
      // pinned from the output-time fallback before getOutputTimestamp() was
      // usable. Now that the same correlation the playhead uses is available,
      // re-project the first practice beat's performance time and hand the
      // difference to the scoring tick so Rust rebases its origin. Bounded and
      // one-shot: a later correlation jitter must never re-time a running
      // attempt, and a correction larger than any plausible startup error is
      // treated as a clock discontinuity rather than silently applied.
      let originCorrection = 0;
      if (run.originProvisional && this.lastOutputSource === 'correlated') {
        run.originProvisional = false;
        const corrected = this.perfAt(run.originAudioTime),
          delta = corrected - run.runPerformance;
        if (Number.isFinite(delta) && Math.abs(delta) > 0.5 && Math.abs(delta) <= 250) {
          run.runPerformance += delta;
          run.boundaryPerf += delta;
          run.originCorrectionMs = delta;
          run.originCorrectionResidualMs = this.lastOutputResidualMs;
          originCorrection = delta;
          playheadDebug.reconcileOrigin(delta);
        }
      }
      const projectedMs =
        Number.isFinite(frameTimestamp) && now - frameTimestamp <= FRAME_DISPATCH_TOLERANCE_MS ? frameTimestamp : now;
      const projectedBeats = elapsedTransportBeats(run, projectedMs);
      const frameInterval = now - lastAnimationFrame;
      performanceProfile.record('animation_frame_interval_ms', frameInterval);
      lastAnimationFrame = now;
      // The HUD measures the PRODUCTION transport frame's own cadence (not
      // the reference overlay's loop), gated so it costs nothing unless a
      // measurement mode is active. This keeps the readout representative of
      // normal playback and usable with the overlay disabled.
      if (playheadHud.active()) {
        playheadHud.sample(frameInterval);
        playheadHud.render(now);
      }
      const beat = offset + elapsedBeats - countBeats;
      let projectedBeat = offset + projectedBeats - countBeats;
      // Clamp jitter-sized backward steps of the presented projection (see
      // PRESENTED_JITTER_BEATS). The callback-time beat is untouched: scoring
      // keeps its own monotonic watermarking against real hit timestamps.
      if (
        Number.isFinite(run.presentedBeat) &&
        projectedBeat < run.presentedBeat &&
        run.presentedBeat - projectedBeat <= PRESENTED_JITTER_BEATS
      )
        projectedBeat = run.presentedBeat;
      run.presentedBeat = Math.min(projectedBeat, options.totalBeats - 0.000001);
      const musicalBeat = Math.min(projectedBeat, options.totalBeats - 0.000001);
      this.lastBeat = Math.min(beat, options.totalBeats);
      // An adopted run is live slightly before its first downbeat; project
      // those negative-axis beats onto the previous bar's tail so the
      // playhead continues through the bar end and wraps at the boundary
      // instead of jumping back or freezing at the seam (issue 127).
      // D5 gap cycle: a quiet bar with hidden visual support rests the
      // presented position on the quiet bar's first beat, so the moving
      // playhead/highway timing reference reveals no within-bar pulse. The
      // callback-time beat that drives scoring is untouched, and the next
      // audible bar begins exactly where the quiet one ended, so the
      // playhead resumes without a rewind.
      const gapBar = musicalBeat >= gapAnchor - 0.000001 ? executedBarOf(musicalBeat, gapAnchor, options.meter) : null;
      const gapQuiet = gapBar != null && gapPhase(this.gap, gapBar) === 'quiet';
      const presentedBeat = gapQuiet && this.gap.hideVisual ? gapAnchor + gapBar * options.meter : musicalBeat;
      const displayBeat = displayBeatOf(presentedBeat);
      const scoreBeat = scoreBeatForDisplay(displayBeat, offset, options);
      const bars = options.displayBars;
      if (displayBeat >= 0 && Array.isArray(bars) && bars.length) {
        const displayBar = Math.floor(scoreBeat / options.meter),
          previous = run.lastDisplayBar;
        if (Number.isInteger(previous) && displayBar !== previous && displayBar !== previous + 1)
          scrollScoreToBeat(scoreBeat);
        run.lastDisplayBar = displayBar;
      }
      // Opt-in comparison channel: record what the presented projection would
      // have been under the former callback-time sampling, so the trace can
      // compare both sampling bases from a single run. Nothing here feeds
      // playback or scoring.
      if (playheadDebug.enabled) {
        const callbackSampleBeat = scoreBeatForDisplay(Math.min(beat, options.totalBeats - 0.000001), offset, options);
        playheadDebug.observe({
          projectionMs: projectedMs,
          now,
          source: audio.lastOutputSource,
          residualMs: audio.lastOutputResidualMs,
          callbackX: positionAtBeat(callbackSampleBeat).x,
        });
      }
      updateScore(scoreBeat, undefined, true);
      if (presentation.isActive()) presentation.position(displayBeat, transport.bpm.value);
      const gapSuppressed = gapQuiet && this.gap.hideVisual;
      // The count-in is preparation until the selected range's first playable
      // beat. Pass that phase explicitly instead of letting the label infer it
      // from the absolute score beat (issue 782).
      const countInActive = !run.adopted && run.countBeats > 0 && beat < offset - 0.000001;
      const preparation = countInActive ? { active: true, beat: beat - offset, beats: run.countBeats } : null;
      visualMetronome.render(
        Math.min(displayBeat, options.totalBeats - 0.000001),
        options.meter,
        subdivision,
        now,
        gapSuppressed ? { suppressed: gapSuppressed, unsupported: gapUnsupported(this.gap) } : null,
        preparation,
      );
      // UI counters and scoring state do not need 60 updates per second. Keep
      // the playhead on every display frame, independent of the WASM work.
      // The scoring/UI tick is also a diagnostic switch: with it off, the
      // playhead and transport keep moving while the scoring/state work stops
      // (results are not saved for such a run), isolating its contribution to
      // frame pacing. Run completion is checked below, independent of this.
      if (
        diagnostics.stateTick &&
        (now - lastStateFrame >= 32 || beat >= options.totalBeats || originCorrection !== 0)
      ) {
        lastStateFrame = now;
        const tickBeat = beat,
          tickNow = now,
          tickStart = run.runPerformance ?? runPerformance;
        // iPadOS evidence: running the WASM scoring/UI tick inside this
        // animation-frame callback was the largest remaining cause of
        // playhead stutter, because its cost extended the same frame's
        // callback batch ahead of that frame's rendering steps. Dispatch it
        // as a separate macrotask instead, so the playhead writes are
        // followed directly by the rendering steps rather than by scoring
        // work; the tick then runs in the interval before the next frame,
        // where it can still contend with (but no longer sits inside) the
        // playhead commit's critical path. This is not a second clock - the
        // transport frame alone decides when scoring work is due, and
        // flushPendingTick keeps pause/stop/completion ordered with any
        // dispatched tick. Neither timeout completion nor rAF completion is
        // itself a presentation fence: the compositor presents
        // asynchronously.
        // The origin correction is delivered synchronously and exactly once:
        // deferral coalesces ticks, and a superseded tick must not lose the
        // rebase while a later frame already reports the corrected origin.
        if (originCorrection !== 0) {
          const started = performance.now();
          onFrame(tickBeat, tickNow, tickStart, originCorrection);
          recordTickDuration(performance.now() - started);
        } else {
          deferTick(() => {
            if (generation !== this.generation) return;
            const started = performance.now();
            onFrame(tickBeat, tickNow, tickStart, 0);
            recordTickDuration(performance.now() - started);
          });
        }
      }
      // Adaptive handoff (issue 127): slightly before the musical boundary,
      // hand the running transport to the successor attempt. The transport
      // callback backstop above usually wins; this rAF trigger covers
      // scheduler ticks that fired early relative to the presented frame.
      if (
        options.continuationCandidate &&
        onHandoff &&
        !run.handoffFired &&
        elapsedBeats >= countBeats + remaining - run.handoffMarginBeats &&
        elapsedBeats < countBeats + remaining
      ) {
        run.handoffFired = true;
        onHandoff();
      }
      if (elapsedBeats >= countBeats + remaining + scoringTailBeats) {
        // The final scoring tick must land before the run is torn down.
        flushPendingTick();
        // An adaptive attempt (issue 127) hands the still-running transport
        // to its successor at the handoff, so this tail must not stop the
        // clock when a successor adopted it. If no successor was launched
        // (session completed or stopped, scoring error) this run still owns
        // the transport and ends here, as a normal completion would.
        if (!options.continuationCandidate || this.activeRun === run) {
          this.stop();
          // With the scoring/UI tick disabled there is no final feedback tick to
          // hide the playhead at the end of the run; do it here so a diagnostic
          // run ends visually identical to a normal one.
          if (!diagnostics.stateTick) updateScore(-1);
        }
        onDone();
      } else this.raf = requestAnimationFrame(frame);
    };
    this.raf = requestAnimationFrame(frame);
    playheadDebug.start({ options, offset, tempoMap, sourceBpm, tempoScale, runPerformance });
    return { runPerformance, runAudio: runPerformance, state: this.state };
  },
  // Guided latency calibration (issue 274): four audibly distinct count-in
  // beats (crisp timbre, accented) followed by twelve woodblock beat cues at
  // a fixed 80 BPM - the first two cues are unscored practice beats and the
  // last ten are measured. Every click is scheduled on the audio context
  // clock and projected into the performance clock with the same output
  // timestamp correlation the playhead uses, so the returned cue times are
  // directly comparable with Web MIDI event timestamps and never depend on a
  // JS callback, setTimeout or animation-frame arrival. stopCalibration()
  // bumps a generation so an in-flight unlock can no longer schedule cues and
  // silences every still-scheduled calibration click.
  async calibration() {
    // Capture the generation before any await (issue 308): a cancellation
    // during the Preparing stage must be observed after the audio unlock and
    // sample loads, otherwise the attempt schedules ghost clicks after the
    // user has already cancelled.
    const generation = this.calibrationGeneration ?? 0;
    await this.ensure();
    if ((this.calibrationGeneration ?? 0) !== generation) return [];
    await this.waitForMetronome('woodblock');
    if ((this.calibrationGeneration ?? 0) !== generation) return [];
    await this.waitForMetronome('crisp');
    if ((this.calibrationGeneration ?? 0) !== generation) return [];
    // Cue times are projected into the performance clock. A projection made
    // while getOutputTimestamp() is unusable AND output latency is not yet
    // established folds the clock-reference error into the saved offset
    // (issue 347 F4: 6-12 ms measured with a cold context). The correlation
    // becomes usable within a few frames, so wait for it (bounded) before
    // scheduling instead of calibrating against a wrong clock.
    for (let attempt = 0; attempt < 30; attempt++) {
      this.outputTime(performance.now());
      if (this.lastOutputSource === 'correlated' || (this.outputContext?.outputLatency ?? 0) > 0) break;
      await new Promise((resolve) => requestAnimationFrame(resolve));
      if ((this.calibrationGeneration ?? 0) !== generation) return [];
    }
    const beatSeconds = 0.75,
      start = this.raw.currentTime + 0.6,
      cues = [],
      sink = new Set();
    this.calibrationVoices = sink;
    for (let i = 0; i < 16; i++) {
      const time = start + i * beatSeconds;
      this.click(time, i < 4, i < 4 ? 'crisp' : 'woodblock', sink);
      if (i >= 4) cues.push(this.perfAt(time));
    }
    if ((this.calibrationGeneration ?? 0) !== generation) {
      for (const source of sink)
        try {
          source.stop();
        } catch {}
      return [];
    }
    return cues;
  },
  stopCalibration() {
    this.calibrationGeneration = (this.calibrationGeneration ?? 0) + 1;
    if (this.calibrationVoices) {
      for (const source of this.calibrationVoices)
        try {
          source.stop();
        } catch {}
      this.calibrationVoices = null;
    }
  },
};

// Fetch and decode the acoustic layers as soon as the app loads. Creating and
// filling AudioBuffers is safe before the browser grants playback; Tone.start()
// remains inside ensure() so autoplay rules are still respected.
try {
  audio.preload();
} catch (error) {
  audio.state = 'unavailable';
  audio.lastSnareError = audioErrorMessage(error);
}

const notation = createNotation({
  diagnosticsDefault,
  diagnostics,
  performanceProfile,
  audio,
  audibleBeat,
  tempoAtBeat,
  visualMetronome,
  playheadHud,
  setHighwayMode,
  savedHighwayMode,
  downloadText,
});
const {
  positionAtBeat,
  playheadDebug,
  setDiagnostic,
  resetDiagnostics,
  renderScore,
  setSelectedBars,
  setAdaptiveFocusBar,
  bindScoreSelection,
  scrollScoreToBeat,
  updateScore,
  queueScoreFeedback: queueNotationFeedback,
  flushScoreFeedback,
  clearScoreFeedback,
  clearScoreFeedbackPreserveViewport,
} = notation;
function setRepeatedTarget(target) {
  notation.setRepeatedTarget(target);
  presentation.setRepeatedTarget(
    target?.expected_id
      ? {
          expected_id: target.expected_id,
          instruction: target.instruction,
        }
      : null,
  );
}
// D5: live timing feedback inside a quiet bar reveals the pulse, so when the
// owning attempt's gap cycle hides visual support, its judgements are
// dropped from the display payloads only. Rust classifies each judgement at
// creation time (`LiveJudgement.suppressed`), binding it to the attempt that
// produced it — a successor launch can never re-label an outgoing attempt's
// drained tail. Canonical scoring, history and the authoritative `live`
// projection are untouched, and support returning never floods the notation
// with withheld judgements because the flag is stable per entry.
const gapFilteredFeedback = (judgements) => {
  if (!Array.isArray(judgements)) return judgements;
  return judgements.filter((entry) => entry?.suppressed !== true);
};

const midiInput = createMidiInput({ performanceProfile });
const {
  MIDI_INPUT_ID_KEY,
  MIDI_INPUT_IDENTITY_KEY,
  initiallyConfiguredMidiInputId,
  selectedMidiInputId,
  connectMidi,
  autoConnectMidi,
  selectMidi,
} = midiInput;

function trapDialogTab(event, selector) {
  if (event.key !== 'Tab') return;
  const root = document.querySelector(selector);
  if (!root) return;
  // `summary` joins the natively focusable controls: disclosure toggles are
  // part of the tab order (the stage map's on-demand detail blocks, issue
  // 761), so the trap must count them or Tab could escape past the last one.
  const focusable = [
    ...root.querySelectorAll(
      'button:not([disabled]),summary,[href],input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])',
    ),
  ].filter((element) => element.getClientRects().length > 0);
  if (!focusable.length) {
    event.preventDefault();
    return;
  }
  const first = focusable[0],
    last = focusable.at(-1),
    active = document.activeElement;
  if (event.shiftKey && (active === first || !root.contains(active))) {
    event.preventDefault();
    last.focus();
  } else if (!event.shiftKey && (active === last || !root.contains(active))) {
    event.preventDefault();
    first.focus();
  }
}
function downloadText(value, name, type) {
  const anchor = document.createElement('a');
  anchor.href = URL.createObjectURL(new Blob([value], { type }));
  anchor.download = name;
  anchor.click();
  setTimeout(() => URL.revokeObjectURL(anchor.href), 500);
}
function downloadJson(value, name) {
  downloadText(value, name, 'application/json');
}

window.rudiment = {
  bindPresentationSnapshot: (provider) => presentation.bind(provider),
  unbindPresentation: () => {
    setHighwayMode(false);
    presentation.unbind();
  },
  presentationActive: () => presentation.isActive(),
  mountPresentationRenderer: (renderer, lanes) => presentation.mount(renderer, lanes),
  presentationExerciseChanged: highwayExerciseChanged,
  presentationConfiguration: (value) => presentation.configure(value),
  presentationJudgements: (value) => presentation.judgements(gapFilteredFeedback(value)),
  savedHighwayMode,
  saveHighwayMode,
  setHighwayMode,
  savedNotationTheme,
  saveNotationTheme,
  savedOnboardingSkip,
  saveOnboardingSkip,
  savedLibraryFilters,
  saveLibraryFilters,
  configuredMidiInputId: () => initiallyConfiguredMidiInputId,
  selectedMidiInputId,
  ensureAudio: () => audio.ensure(),
  audioState: () => audio.state,
  audioDiagnostics: () => ({
    state: audio.state,
    contextState: audio.raw?.state ?? 'uninitialised',
    activeRun: Boolean(audio.activeRun),
    currentBeat: audio.activeRun ? audibleBeat(audio.activeRun) : audio.lastBeat,
    referenceNoteCount: audio.activeRun?.referenceNoteCount ?? 0,
    runMetronome: audio.activeRun?.metronome ?? false,
    runTimbre: audio.activeRun?.timbre ?? null,
    activeVoices: audio.voices.size,
    scheduledVoices: audio.scheduledVoices.size,
    openHatVoices: audio.openHatVoices.size,
    snareGain: audio.snareGain?.gain.value ?? 0,
    clickGain: audio.clickGain?.gain.value ?? 0,
    sampleLayers: audio.buffers.filter(Boolean).length,
    drumSampleCount: Object.values(audio.drumBuffers).filter((layers) => layers?.some(Boolean)).length,
    drumLayerCount: Object.values(audio.drumBuffers).reduce(
      (sum, layers) => sum + (layers?.filter(Boolean).length ?? 0),
      0,
    ),
    drumSampleErrors: { ...audio.drumSampleErrors },
    drumStarts: { ...audio.drumStarts },
    missingDrumSamples: [...unsupportedDrumSamples],
    metronomeSampleCount: Object.values(audio.metronomeBuffers).filter(Boolean).length,
    metronomeSampleNames: Object.keys(audio.metronomeBuffers),
    metronomeSampleErrors: { ...audio.metronomeSampleErrors },
    sampleErrors: [...audio.sampleErrors],
    snareStarts: audio.snareStarts,
    lastSnareError: audio.lastSnareError,
    lastMetronomeError: audio.lastMetronomeError,
    transportBpm: Tone.getTransport().bpm.value,
    transportTicks: Tone.getTransport().ticks,
    continuationAdoptions: audio.continuationAdoptions,
    originProvisional: audio.activeRun?.originProvisional ?? false,
    originSource: audio.activeRun?.originSource ?? null,
    originPerformanceMs: audio.activeRun?.runPerformance ?? null,
    originAudioTime: audio.activeRun?.originAudioTime ?? null,
    originCorrectionMs: audio.activeRun?.originCorrectionMs ?? 0,
    originCorrectionResidualMs: audio.activeRun?.originCorrectionResidualMs ?? null,
    metronomeClickSchedule: audio.clickLog.map((entry) => ({
      performanceTime: entry.performanceTime,
      beat: entry.beat,
      level: entry.level,
      accented: entry.accented,
      quiet: entry.quiet ?? false,
    })),
    clickMix: { ...audio.clickMix, subdivisions: [...audio.clickMix.subdivisions] },
    beatPattern: audio.beatPattern,
    gap: { ...audio.gap },
    referenceSchedule: audio.referenceLog.map((entry) => ({
      performanceTime: entry.performanceTime,
      beat: entry.beat,
      instrument: entry.instrument,
    })),
    layerPeaks: [...audio.layerPeaks],
    layerGains: [...audio.layerGains],
    velocityGains: Array.from({ length: 127 }, (_, index) => velocityGain(index + 1)),
    velocityLayers: Array.from({ length: 127 }, (_, index) => velocityLayers(index + 1)),
  }),
  identifyMetronomeBuffer: (buffer) =>
    Object.entries(audio.metronomeBuffers).find(([, sample]) => sample === buffer)?.[0] ?? null,
  playSnare: (velocity) => audio.monitorSnare(velocity),
  playDrum: (instrument, articulation, velocity) => audio.monitorDrum(instrument, articulation, velocity),
  previewClick: async (timbre, accent = true) => {
    await audio.ensure();
    await audio.waitForMetronome(timbre);
    audio.click(
      audio.raw.currentTime + 0.03,
      accent,
      timbre,
      null,
      clickLevel(audio.clickMix, 0, accent, accent ? 0 : 1, ''),
    );
  },
  setVolumes: (snare, click) => {
    if (audio.snareGain) audio.snareGain.gain.value = snare;
    if (audio.clickGain) audio.clickGain.gain.value = click * 1.5;
  },
  setClickMix: (accent, main, ...subdivisions) => audio.setClickMix({ accent, main, subdivisions }),
  setBeatPattern: (codes) => audio.setBeatPattern(codes),
  startAudio: (options, frame, done, handoff) => audio.start(options, frame, done, handoff),
  setAudioTempo: (bpm) => audio.setTempo(bpm),
  currentAudioBeat: (now) => (audio.activeRun ? audibleBeat(audio.activeRun, now) : Number.NaN),
  settledAudioBeat: () => audio.lastBeat,
  audioOutputRunning: () => !!audio.raw && audio.raw.state === 'running',
  stopAudio: () => audio.stop(),
  pauseAudio: () => audio.stop(true),
  startCalibration: () => audio.calibration(),
  stopCalibration: () => audio.stopCalibration(),
  renderScore,
  setSelectedBars,
  setAdaptiveFocusBar,
  setRepeatedTarget,
  bindScoreSelection,
  scrollScoreToBeat,
  updateScore,
  queueScoreFeedback: (judgements) => queueNotationFeedback(gapFilteredFeedback(judgements)),
  flushScoreFeedback,
  clearScoreFeedback,
  clearScoreFeedbackPreserveViewport,
  connectMidi,
  autoConnectMidi,
  selectMidi,
  chooseMidi,
  loadBundled,
  loadBundledFromLibrary,
  fetchBundledMidi,
  cancelExerciseLoad,
  bindDrop,
  trapDialogTab,
  performanceDiagnostics: () => performanceProfile.snapshot(),
  resetPerformanceDiagnostics: () => performanceProfile.reset(),
  playheadDebugSnapshot: () => playheadDebug.snapshot(),
  resetPlayheadDebug: () => playheadDebug.reset(),
  playheadDebugCsv: () => playheadDebug.csv(),
  exportPlayheadDebugCsv: () => playheadDebug.export(),
  diagnosticsSnapshot: () => ({ ...diagnostics }),
  setDiagnostic: (name, value) => setDiagnostic(name, value),
  resetDiagnostics: () => resetDiagnostics(),
  bridgeBuild: () => BRIDGE_BUILD,
  playheadHudSnapshot: () => playheadHud.snapshot(),
  saveSession,
  loadSessions,
  loadSessionPage,
  sessionLoadStats: () => ({ ...sessionLoadStats }),
  loadSessionDetail,
  getCoachHistoryContext,
  saveCoachLesson,
  loadLatestCoachLesson,
  clearCoachHistory,
  saveWarmUpSession,
  loadWarmUpSessions,
  clearHistory,
  setPracticeActive,
  setWakeLockActive: (active) => wakeLock.setActive(Boolean(active)),
  loadPracticeTime,
  saveSettings,
  loadSettings,
  saveProfile,
  loadProfiles,
  loadProfileRegistry,
  selectProfile,
  switchUser,
  enableMultiUser,
  addProfile,
  renameProfile,
  deleteProfile,
  resetLocalSetup,
  saveImport,
  loadImports,
  loadImport,
  loadSavedImport,
  deleteImport,
  saveLastImport,
  loadFavourites,
  saveFavourites,
  exportHistory,
  importHistory,
};
