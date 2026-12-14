# Physical MIDI wrapper timestamp audit (issue 41, P1 F20)

Status: **instrumentation landed, physical verification blocked**. This change
adds the measurement surface and regression tests for the wrapper-timestamp
forensics. It does **not** change scoring, does not adapt timestamp domains,
and does **not** claim the iPad playhead-jitter symptom is understood or
resolved.

## Investigation scope and reconciliation

Audit report references (original-audit revision `165ec7c`) reconciled against
the current branch before any change:

| Concern | Current location |
| --- | --- |
| Wrapper message listener forwards `event.timestamp` | `web/js/bridge.js` `bindMidiInputs` (single `midimessage` listener) |
| Wrapper stamp consumed by the practice pipeline | `web/src/main.rs` MIDI callback → `midi_hit(...)` → `ObservedHit::timestamp_ms` |
| Missing-stamp fallback to `performance.now()` | `web/src/main.rs` MIDI callback (`event.timestamp.unwrap_or_else`) |
| Late-delivery recovery or quarantine at the scoring watermark | `crates/core/src/scoring.rs` `IncrementalScorer::observe_with_arrival` (`DeliveryOutcome::Recovered` / `DeliveryOutcome::Quarantined`) |

Scoring still consumes the wrapper stamp exactly as delivered, calibrated
against the Tone.Transport-derived session clock, exactly as before this
change. The event-time boundary is unchanged
(`T − E > G + max(C, 0) − C`), but a delivery behind the confirmed watermark is
now handled instead of aborting the attempt: it is recovered when an
unconfirmed expected note of the correct instrument still reaches it (issue
416), otherwise quarantined (issue 376). Either way no settled result is
reopened, and the event time, watermark, instrument and receipt delay are
recorded in the MIDI diagnostics surface. Focused coverage:
`v4_delivery_contract_matrix_matches_the_documented_grace_and_calibration_bound`,
`v4_late_attributable_delivery_is_recovered_and_scored_once` and
`v4_late_non_attributable_delivery_is_quarantined_without_changing_confirmed_results`
in `crates/core`.

## Wrapper identification (static evidence, not physical verification)

- The MIDI wrapper is **WebMidi.js 3.3.1**, pinned in `package.json` and
  bundled by Trunk.
- WebMidi.js 3.3.1 does not generate its own stamps for inbound messages: its
  `Input`/`InputChannel` handling forwards the browser's
  `MIDIMessageEvent.timeStamp` verbatim
  (`node_modules/webmidi/dist/esm/webmidi.esm.js`, `timestamp: e.timeStamp`
  in `Input._onMidiMessage`, and `Object.assign({}, e)` in
  `InputChannel._processMidiMessageEvent`).
- Therefore `event.timestamp` in `bindMidiInputs` is whatever time domain the
  *browser's Web MIDI implementation* puts into `MIDIMessageEvent.timeStamp`.
  The Web MIDI spec describes it as a `DOMHighResTimeStamp`, but WebKit has
  historically exposed event stamps on other domains, so the actual domain on
  the physical iPad (exact Safari/iPadOS version still unknown) must be
  **measured**, not assumed. The app currently assumes
  performance-clock milliseconds (the same domain as Tone.Transport-derived
  positions); a foreign-domain stamp would not fail loudly in scoring, it
  would silently produce nonsense event times.

## What this change adds

1. **Receipt time.** `bindMidiInputs` takes `performance.now()` the moment the
   wrapper hands over the message and sends it beside the wrapper stamp
   (`receiptMs`), before any envelope or scoring work.
2. **Per-message diagnostics.** Every retained diagnostics sample (note-on,
   note-off, CC and other) now shows:
   - the wrapper stamp, or `stamp missing` when the wrapper sent none;
   - `Δreceipt ±X.XXX ms` — receipt clock minus wrapper stamp (delivery skew);
   - `⚠ stamp-domain` when the stamp sits more than 60 s from the receipt
     clock, which cannot be a performance-origin stamp for a live hit and
     points at a foreign time domain (epoch-like native stamps land here).
3. **Window audit line** (`midi-stamp-audit`, above the message rows):
   wrapper version, stamp counts (missing / non-finite / foreign-domain),
   monotonicity violations (wrapper stamps going backwards in arrival order),
   delivery-burst runs (consecutive messages delivered within 1 ms) with the
   largest burst, and the maximum observed receipt delay. The audit is always
   derived from exactly the samples shown next to it.
4. **Wrapper version.** The bridge's state message reports
   `WebMidi.version`, recorded so a physical session can quote the exact
   wrapper build.

All of this is diagnostics-only and gated behind the existing diagnostics
observation machinery: no reactive publication or DOM work while no
diagnostics view is open, no extra clock in the musical pipeline, and no
change to what scoring receives.

## Regression tests added

- `web/src/main.rs` unit tests: per-message line format with receipt skew,
  foreign-domain flag and missing-stamp text; `StampDomain` classification
  (in-domain, epoch-like foreign, far-past foreign, non-finite, missing,
  unknown); window audit summary (non-monotonic stamps, burst runs and
  largest burst, maximum receipt delay, missing/foreign/non-finite counts);
  the audit line formatting including the wrapper version; and that a
  published list and its audit summary come from the same ring snapshot.
- `tests/e2e/midi-diagnostics-gating.spec.ts`: a burst through the real
  WebMidi.js forwarding path (note-on, note-off, CC with an epoch-like
  stamp) must surface the skew on every row, flag the foreign-domain stamp
  per message, and report the wrapper version and burst/foreign counts in
  the audit line. This exercises wrapper forwarding with synthetic stamps
  only — see the blocker below.

## Physical-device procedure (blocked here, executable with the iPad)

Record before capture:

- exact device model and OS version, browser and version, WebMidi.js version
  (shown in the audit line), connection type (USB/Lightning, network,
  Bluetooth), audio route (headphones/speakers) and sample rate.

Capture:

1. Open settings → MIDI diagnostics and keep it open.
2. Play steady single hits, then deliberate bursts (chokes/flams, fast
   single strokes), including note-offs and CC (pedal/hi-hat).
3. Record the visible rows (`Δreceipt` distribution, any `⚠ stamp-domain`,
   `stamp missing`) and the audit line (monotonicity violations, burst runs,
   max Δreceipt). Extend the 12-message ring or record externally if longer
   windows are needed.
4. Repeat across a page suspension/route change (lock screen, audio route
   switch) and watch for domain jumps or reordering.
5. Correlate with the scoring watermark and onset feedback from the
   practice view for the same hits.

Decision gate (unchanged by this work): only if measurements show a foreign
domain, non-monotonic stamps or burst sizes that materially violate the
scorer's watermark assumptions should timestamp-domain adaptation be
implemented — as an explicit, tested conversion, never by silently re-timing
or accepting late events. Until then the scorer keeps rejecting unreliable
late deliveries.

## Blocker and outstanding work

- **No physical iPad or MIDI kit is available in this automation
  environment.** Desktop synthetic stamps (dispatched at
  `performance.now()`) cannot establish a physical wrapper's timestamp
  domain, receipt delays, burst distributions or suspension behaviour.
- Outstanding: record device/OS/browser/wrapper versions on the physical
  iPad; capture and analyse real stamp/arrival distributions including
  bursts, note-offs, CC, suspension and route changes; correlate with the
  watermark and onset feedback; extend the 12-message diagnostics ring or
  add an export path if a longer capture is needed; only then decide on
  domain adaptation. Cross-reference issue #36 (jerky playhead on the same
  device) and report F24 before remediating either symptom.
- Explicit non-claims: no physical-device verification was performed; no
  scoring or timing behaviour was changed; the iPad jitter symptom is not
  resolved by this change.
