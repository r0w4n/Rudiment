# Visual metronome workload isolation and prototype comparison protocol (issue 74)

Follow-up to closed #40 (F16 channel isolation) and #42 (F24 metrics). This
document records what was verified to be missing, what was added, and the
reproducible target-device (iPad) comparison protocol that must be run before
any permanent redesign of the visual metronome. It deliberately does not
repeat the #40 profiling or the #42 metrics implementation: issue #73 has not
established a measurement gap in them, so their channel isolation,
instrumentation and phase-safe optimisations are reused as-is.

## Verified gap and what was added

- **No aggregate visual-off control existed.** The Settings drawer exposed
  independent switches (hit feedback, beat lights, sweep needle, dot pulses,
  auto-scroll camera), and the "Minimal playhead-only" preset deliberately
  enables the reference overlay, which adds visual overhead of its own. So
  there was no single switch producing a clean visual-off baseline.
  **Added:** the session-only `visualsOff` diagnostic ("All visuals off
  (aggregate)"). It is an override read through by every shipped optional
  visual channel; per-channel switches keep their positions, so switching the
  aggregate off restores the previous bisection state exactly. Flipping it on
  stops the visual metronome through the existing teardown path
  (`visualMetronome.stop()`): compositor needle/pulse/glow/highlight
  animations cancelled, pending pulse observations cleared, label bookkeeping
  cleared. The audible click, the transport, the playhead and scoring are
  read through no channel of this switch and keep running; result saving is
  untouched (unlike `stateTick`, which is intentionally not part of the
  aggregate because it invalidates the run).
- **No lightweight alternative to compare against existed.** **Added:** the
  session-only `metronomePrototype` diagnostic: a single stationary dot,
  mounted only while the channel is enabled, whose OPACITY alone animates
  (no transform, no layout, no label or meter writes), pre-armed on the
  animation timeline at the click's output timestamp with the same mechanism
  as the beat pulses (F24's phase-locked arming). The aggregate switch
  deliberately does not suppress the prototype, so "aggregate on + prototype
  on" is the comparison configuration with two toggles.

## Instrumentation reused (no new measurement framework)

- Per-channel arming cost: `metronome_pulse_arm_ms`,
  `metronome_lights_arm_ms`, `metronome_needle_arm_ms` and, for the
  prototype, `metronome_prototype_arm_ms`, recorded only while Performance
  counters are enabled (`window.rudiment.performanceDiagnostics()`).
- Scheduled-vs-observed onset: `metronome_visual_jitter_ms` for the pulses
  and `metronome_prototype_jitter_ms` for the prototype, plus the
  `data-pulse`/`data-scheduled-at` and, for the prototype,
  `data-proto-beat`/`data-proto-scheduled-at` attributes the metronome e2e
  suites already observe.
- Frame pacing: the existing playhead HUD (shown whenever any measurement
  mode is active) and `playheadDebugSnapshot()` if the overlay is used.

## Target-device (iPad) comparison protocol

Record once per session, and repeat per configuration:

1. **Environment record:** device model, iPadOS version, Low Power Mode
   state (on/off), charger state, whether Safari is the sole foreground tab,
   viewport (Settings → Safari shows; or `window.innerWidth/Height`,
   `devicePixelRatio`), Reduce Motion setting, refresh rate if reported
   (`matchMedia('(prefers-reduced-motion)')` and screen refresh via a quick
   rAF sample), and the app's bridge build (`rudiment.bridgeBuild()`).
2. **Exercise and tempo:** the same exercise, meter, subdivision, count-in
   (0) and BPM for every configuration in the comparison; notate bar
   selection if noncontiguous.
3. **Run matrix (each ≥ 60 s of steady playback, at least three runs):**
   - **Baseline (uninstrumented):** aggregate visual-off, Performance
     counters OFF, reference overlay OFF. This is the audible-only control
     with no visual scheduling or mutations.
   - **Current full display:** all channels at defaults, instrumentation
     OFF.
   - **Per-channel bisection:** needle-only, pulses-only, lights-only
     (existing switches) to attribute any residual workload.
   - **Prototype-only:** aggregate visual-off + prototype indicator.
   - Optionally: prototype + Performance counters ON for the arm-cost and
     jitter percentiles; keep that run separate from the uninstrumented
     comparisons.
4. **Recordings per run:** screen capture (with the audible click audible in
   the recording if possible), the HUD readout noted before stopping, and
   for instrumented runs `performanceDiagnostics()` percentiles read out
   after stopping. The prototype/pulse jitter metrics compare the observed
   transport-frame drain time against the click's scheduled output
   timestamp; visual-onset verification against the audible click uses the
   screen capture (spot-check that the flash/dot onset and the click align
   within a frame at the capture frame rate).
5. **Decision rule:** a permanent redesign (replacing the current display
   with the prototype or another lightweight indicator) requires comparative
   evidence from this protocol on the target device: consistently worse
   frame pacing or scheduling-vs-onset jitter for the current display across
   runs, attributable by the bisection to specific channels, with the
   prototype measurably better under the same workload. A desktop-only
   improvement is not sufficient evidence (the issue #73 record shows
   desktop does not reproduce the reported iPadOS behaviour).

## Verification

- `tests/e2e/metronome-visual-off.spec.ts` covers: the aggregate switch
  stops needle animation and label bookkeeping while
  `currentAudioBeat()` keeps advancing, and is reversible; the prototype
  runs alone with an opacity-only animation, its own pre-armed timing
  channel, and no shipped-channel writes.
- Audio/visual phase and scoring are preserved by construction: the
  prototype is armed from the same Tone.Transport schedule callback and
  output timestamp as the audible click (no second clock), and the
  aggregate reads through no scoring or result-saving path.
