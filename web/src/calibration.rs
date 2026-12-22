//! Guided latency calibration: the audio-led measurement session, its
//! robust offset estimate and the onboarding calibration surface.

use js_sys::Function;
use leptos::prelude::*;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, prelude::*};

// Guided latency calibration (issue 274). The calibration is audio-led: the
// bridge schedules four count-in clicks on a distinct timbre, then twelve
// equally spaced beat cues at a fixed 80 BPM - the first two cues are
// explicitly unscored practice beats, the last ten are measured. Errors are
// `MIDI event timestamp - expected audible click timestamp` in the shared
// performance clock (Web Audio output-timestamp correlation), so the measured
// signed offset keeps the established convention and the scoring pipeline
// continues to subtract it unchanged.
pub(super) const CAL_COUNT_IN_BEATS: usize = 4;
pub(super) const CAL_PRACTICE_BEATS: usize = 2;
pub(super) const CAL_MEASURED_BEATS: usize = 10;
/// 80 BPM - a comfortable fixed tempo for striking along with the clicks.
pub(super) const CAL_BEAT_MS: f64 = 750.0;
/// Matching window, comfortably below half a beat; windows of adjacent cues
/// therefore never overlap at this tempo, so a hit can only ever be eligible
/// for one cue and nearest-eligible matching stays unambiguous.
pub(super) const CAL_WINDOW_MS: f64 = 300.0;
/// Extra margin after a cue window closes before the timer marks the beat as
/// missed, so a hit stamped exactly at the window edge is still processed
/// before its window is judged.
pub(super) const CAL_WINDOW_CLOSE_MARGIN_MS: f64 = 60.0;
/// Quality gate: at least seven of the ten measured beats must be well
/// matched and retained after outlier rejection.
const CAL_MIN_VALID_HITS: usize = 7;
/// Quality gate: retained errors must not be more dispersed than this robust
/// spread (scaled median absolute deviation). Deterministic and testable;
/// verified against real hardware before shipping.
const CAL_MAX_DISPERSION_MS: f64 = 30.0;
/// Outlier rejection: robust median + scaled MAD rule with a floor so an
/// unusually tight run cannot reject near-identical samples.
const CAL_OUTLIER_SIGMA_SCALE: f64 = 3.0;
const CAL_MAD_TO_SIGMA: f64 = 1.4826;
const CAL_OUTLIER_FLOOR_MS: f64 = 25.0;

/// The displayed measurement ordinal for one measured cue, 1/10 through
/// 10/10. It is derived from the audio-scheduled cue's own timer — never from
/// a hit or a closed window — so the sequence stays stable between clicks
/// regardless of early, late, duplicate, missed or unrelated hits.
pub(super) fn measured_cue_ordinal(cue_index: usize) -> usize {
    debug_assert!(cue_index >= CAL_PRACTICE_BEATS);
    cue_index - CAL_PRACTICE_BEATS + 1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CalibrationStage {
    Idle,
    Preparing,
    CountIn,
    Practice,
    Measuring,
    Result,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalibrationSlot {
    Practice,
    Measured,
}

#[derive(Debug, Clone, Copy)]
struct CalibrationCue {
    /// Expected audible presentation time in the shared performance clock.
    time: f64,
    slot: CalibrationSlot,
    /// Error (ms) of the matched hit; `None` while the cue is unconsumed.
    matched: Option<f64>,
    /// Set when the cue's window closed without an eligible hit.
    missed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum CalibrationHit {
    Practice { beat: usize },
    Measured { beat: usize, error_ms: f64 },
    Extra,
}

/// Robust calibration result; `consistent` is the quality gate deciding
/// whether the suggested offset may be applied at all.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct CalibrationOutcome {
    pub(super) suggested_offset_ms: Option<f64>,
    valid: usize,
    missed: usize,
    rejected: usize,
    extras: usize,
    pub(super) consistent: bool,
}

/// State machine for one guided calibration attempt. Matching never zips the
/// nth hit with the nth cue: each hit is paired with the nearest eligible,
/// not-yet-consumed cue inside the window, so a stray, early, late, duplicate
/// or unrelated hit can never shift the remaining beat assignments.
#[derive(Debug, Default)]
pub(super) struct CalibrationSession {
    cues: Vec<CalibrationCue>,
    extras: usize,
}

impl CalibrationSession {
    /// `cue_times` holds all practice + measured cue times in the shared
    /// performance clock, practice beats first.
    pub(super) fn new(cue_times: Vec<f64>) -> Self {
        let cues = cue_times
            .into_iter()
            .enumerate()
            .map(|(index, time)| CalibrationCue {
                time,
                slot: if index < CAL_PRACTICE_BEATS {
                    CalibrationSlot::Practice
                } else {
                    CalibrationSlot::Measured
                },
                matched: None,
                missed: false,
            })
            .collect();
        Self { cues, extras: 0 }
    }

    // Retained for deterministic session accounting in the calibration tests;
    // the visible ordinals no longer read them (issue 286).
    #[cfg_attr(not(test), allow(dead_code))]
    fn practice_hit_count(&self) -> usize {
        self.cues
            .iter()
            .take(CAL_PRACTICE_BEATS)
            .filter(|cue| cue.matched.is_some())
            .count()
    }

    pub(super) fn measured_matched(&self) -> usize {
        self.cues
            .iter()
            .skip(CAL_PRACTICE_BEATS)
            .filter(|cue| cue.matched.is_some())
            .count()
    }

    /// Measured beats whose window has closed - consumed by a hit or marked
    /// missed. Kept for deterministic session accounting in tests; the
    /// visible measurement ordinal is driven by the audio-scheduled cue
    /// timers, never by window closures (issue 286).
    #[cfg_attr(not(test), allow(dead_code))]
    fn measured_windows_closed(&self) -> usize {
        self.cues
            .iter()
            .skip(CAL_PRACTICE_BEATS)
            .filter(|cue| cue.matched.is_some() || cue.missed)
            .count()
    }

    /// Pair one accepted hit (snare Note On, positive velocity) with its cue.
    /// Ties resolve to the earliest eligible cue; hits outside every open
    /// window are extras and never advance the counter.
    pub(super) fn record(&mut self, timestamp_ms: f64) -> CalibrationHit {
        let mut best: Option<(usize, f64)> = None;
        for (index, cue) in self.cues.iter().enumerate() {
            if cue.matched.is_some() {
                continue;
            }
            let distance = (timestamp_ms - cue.time).abs();
            if distance > CAL_WINDOW_MS {
                continue;
            }
            if best.is_none_or(|(_, best_distance)| distance < best_distance) {
                best = Some((index, distance));
            }
        }
        let Some((index, _)) = best else {
            self.extras += 1;
            return CalibrationHit::Extra;
        };
        let cue = &mut self.cues[index];
        let error_ms = timestamp_ms - cue.time;
        cue.matched = Some(error_ms);
        match cue.slot {
            CalibrationSlot::Practice => CalibrationHit::Practice { beat: index + 1 },
            CalibrationSlot::Measured => CalibrationHit::Measured {
                beat: index - CAL_PRACTICE_BEATS + 1,
                error_ms,
            },
        }
    }

    /// Close a cue's window: an unconsumed cue becomes a miss without
    /// shifting any following beat assignment.
    pub(super) fn close_window(&mut self, cue_index: usize) {
        if let Some(cue) = self.cues.get_mut(cue_index)
            && cue.matched.is_none()
        {
            cue.missed = true;
        }
    }

    /// Robust offset derivation: warm-up beats are excluded by construction
    /// (only measured cues contribute), obvious outliers are rejected with a
    /// documented median + scaled-MAD rule, and the estimate itself is the
    /// median of the retained errors so one bad tap cannot skew the result.
    pub(super) fn outcome(&self) -> CalibrationOutcome {
        let errors: Vec<f64> = self
            .cues
            .iter()
            .skip(CAL_PRACTICE_BEATS)
            .filter_map(|cue| cue.matched)
            .collect();
        let missed = CAL_MEASURED_BEATS.saturating_sub(errors.len());
        let mut retained = errors.clone();
        let rejected = if errors.len() < 2 {
            0
        } else {
            let med = median(&errors);
            let mad = median(
                &errors
                    .iter()
                    .map(|error| (error - med).abs())
                    .collect::<Vec<_>>(),
            );
            let spread =
                (CAL_OUTLIER_SIGMA_SCALE * CAL_MAD_TO_SIGMA * mad).max(CAL_OUTLIER_FLOOR_MS);
            let before = retained.len();
            retained.retain(|error| (error - med).abs() <= spread);
            before - retained.len()
        };
        let offset = (!retained.is_empty()).then(|| median(&retained));
        let dispersion = if retained.len() < 2 {
            0.0
        } else {
            let med = median(&retained);
            CAL_MAD_TO_SIGMA
                * median(
                    &retained
                        .iter()
                        .map(|error| (error - med).abs())
                        .collect::<Vec<_>>(),
                )
        };
        let consistent = errors.len() >= CAL_MIN_VALID_HITS
            && retained.len() >= CAL_MIN_VALID_HITS
            && dispersion <= CAL_MAX_DISPERSION_MS;
        CalibrationOutcome {
            suggested_offset_ms: offset,
            valid: errors.len(),
            missed,
            rejected,
            extras: self.extras,
            consistent,
        }
    }
}

/// Even-length samples average the two middle values; odd lengths take the
/// middle value. Sorts by total order so NaN inputs cannot reorder silently.
fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    match sorted.len() {
        0 => 0.0,
        len if len % 2 == 0 => (sorted[len / 2 - 1] + sorted[len / 2]) / 2.0,
        len => sorted[len / 2],
    }
}

/// One scheduled calibration callback. The timeout handle is retained next to
/// its closure so cancellation can clear the browser timer before the closure
/// is dropped (issue 308): dropping a `Closure` while its timeout is still
/// pending leaves the browser holding freed WASM callback memory, which
/// surfaces later as recurring uncaught closure errors.
pub(super) struct CalibrationTimer {
    handle: i32,
    _closure: Closure<dyn Fn()>,
}

/// Shared timer registry for one guided calibration attempt.
type CalibrationTimers = Rc<RefCell<Vec<CalibrationTimer>>>;

/// Cancel every pending calibration timeout, then release its closure. The
/// timeout is always cleared first, so no callback can ever be invoked after
/// its WASM closure has been dropped.
pub(super) fn clear_calibration_timers(timers: &CalibrationTimers) {
    let pending = timers.borrow_mut().drain(..).collect::<Vec<_>>();
    if pending.is_empty() {
        return;
    }
    let window = web_sys::window();
    for timer in pending {
        if let Some(window) = window.as_ref() {
            window.clear_timeout_with_handle(timer.handle);
        }
        drop(timer);
    }
}

/// Schedule one calibration timer. Timers are retained until the next
/// attempt, guard themselves with the session epoch, and only ever close cue
/// windows or refresh progress labels - a hit's measurement always comes from
/// its own timestamp compared against the audio-scheduled cue time.
#[allow(clippy::type_complexity)]
pub(super) fn schedule_calibration_timer(
    timers: &CalibrationTimers,
    delay_ms: f64,
    task: impl Fn() + 'static,
) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let closure = Closure::wrap(Box::new(task) as Box<dyn Fn()>);
    let Ok(handle) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
        closure.as_ref().unchecked_ref::<Function>(),
        delay_ms.max(0.0).round() as i32,
    ) else {
        return;
    };
    timers.borrow_mut().push(CalibrationTimer {
        handle,
        _closure: closure,
    });
}

#[cfg(test)]
mod calibration_tests {
    use super::*;

    /// A full session with cues 750 ms apart from an arbitrary base time.
    fn full_session() -> CalibrationSession {
        CalibrationSession::new(
            (0..CAL_PRACTICE_BEATS + CAL_MEASURED_BEATS)
                .map(|index| 10_000.0 + index as f64 * CAL_BEAT_MS)
                .collect(),
        )
    }

    /// Strike the cue at `cue_index` with the given signed error.
    fn strike(session: &mut CalibrationSession, cue_index: usize, error: f64) -> CalibrationHit {
        let cue_time = session.cues[cue_index].time;
        session.record(cue_time + error)
    }

    fn measured_hits(offsets: &[f64]) -> CalibrationSession {
        let mut session = full_session();
        for (measured, offset) in offsets.iter().enumerate() {
            strike(&mut session, CAL_PRACTICE_BEATS + measured, *offset);
        }
        session
    }

    #[test]
    fn perfect_hits_match_each_cue_in_order() {
        let session = measured_hits(&[0.0; CAL_MEASURED_BEATS]);
        for measured in 0..CAL_MEASURED_BEATS {
            assert!(
                session.cues[CAL_PRACTICE_BEATS + measured]
                    .matched
                    .is_some()
            );
        }
        let outcome = session.outcome();
        assert_eq!(outcome.suggested_offset_ms, Some(0.0));
        assert_eq!(outcome.valid, CAL_MEASURED_BEATS);
        assert_eq!(outcome.missed, 0);
        assert_eq!(outcome.rejected, 0);
        assert!(outcome.consistent);
    }

    #[test]
    fn consistent_offset_keeps_its_sign() {
        let early = measured_hits(&[-60.0; CAL_MEASURED_BEATS]);
        assert_eq!(early.outcome().suggested_offset_ms, Some(-60.0));
        let late = measured_hits(&[45.0; CAL_MEASURED_BEATS]);
        assert_eq!(late.outcome().suggested_offset_ms, Some(45.0));
    }

    #[test]
    fn practice_beats_are_excluded_by_design() {
        let mut session = full_session();
        for practice in 0..CAL_PRACTICE_BEATS {
            assert!(matches!(
                strike(&mut session, practice, 250.0),
                CalibrationHit::Practice { .. }
            ));
        }
        let outcome = session.outcome();
        assert_eq!(outcome.suggested_offset_ms, None);
        assert_eq!(outcome.valid, 0);
        assert_eq!(outcome.missed, CAL_MEASURED_BEATS);
        assert!(!outcome.consistent);
        // A wild-but-in-window practice error can never leak into the
        // measured estimate.
        let mut session = measured_hits(&[20.0; CAL_MEASURED_BEATS]);
        for practice in 0..CAL_PRACTICE_BEATS {
            strike(&mut session, practice, 250.0);
        }
        assert_eq!(session.outcome().suggested_offset_ms, Some(20.0));
    }

    #[test]
    fn missed_beat_does_not_shift_following_assignments() {
        let mut session = full_session();
        // Measured beats 1 and 2 are struck; beat 3 is skipped; beat 4 is
        // struck with its own signed error.
        strike(&mut session, 2, 10.0);
        strike(&mut session, 3, 14.0);
        assert_eq!(
            strike(&mut session, 5, 22.0),
            CalibrationHit::Measured {
                beat: 4,
                error_ms: 22.0
            }
        );
        session.close_window(4);
        let outcome = session.outcome();
        assert_eq!(outcome.valid, 3);
        // Every unmatched measured beat is a miss once the attempt ends.
        assert_eq!(outcome.missed, CAL_MEASURED_BEATS - outcome.valid);
        assert_eq!(outcome.suggested_offset_ms, Some(14.0));
    }

    #[test]
    fn early_hits_before_the_first_window_are_extras() {
        let mut session = full_session();
        let before = session.cues[0].time - CAL_WINDOW_MS - 1.0;
        assert_eq!(session.record(before), CalibrationHit::Extra);
        assert_eq!(session.extras, 1);
        // The premature hit did not consume anything.
        assert_eq!(session.practice_hit_count(), 0);
    }

    #[test]
    fn duplicate_and_unrelated_hits_cannot_shift_mapping() {
        let mut session = full_session();
        assert!(matches!(
            strike(&mut session, 2, 5.0),
            CalibrationHit::Measured { .. }
        ));
        // A bounced duplicate inside the same window finds no open cue.
        assert_eq!(strike(&mut session, 2, 8.0), CalibrationHit::Extra);
        // The next strike still pairs with measured beat 2, not beat 3.
        assert_eq!(
            strike(&mut session, 3, 12.0),
            CalibrationHit::Measured {
                beat: 2,
                error_ms: 12.0
            }
        );
    }

    #[test]
    fn late_hit_beyond_the_window_is_extra() {
        let mut session = full_session();
        let late = session.cues[2].time + CAL_WINDOW_MS + 1.0;
        assert_eq!(session.record(late), CalibrationHit::Extra);
    }

    #[test]
    fn nearest_eligible_cue_wins_rather_than_zipping() {
        // Compressed cues with overlapping windows: a hit between two open
        // cues must pair with the nearest one, ties to the earliest.
        let mut session = CalibrationSession::new(vec![1_000.0, 1_100.0, 1_200.0, 1_300.0]);
        assert_eq!(
            session.record(1_150.0),
            CalibrationHit::Practice { beat: 2 }
        );
        assert!(session.cues[0].matched.is_none());
        assert!(session.cues[1].matched.is_some());
    }

    #[test]
    fn closing_a_window_keeps_the_counter_honest() {
        let mut session = measured_hits(&[10.0, 12.0]);
        assert_eq!(session.measured_windows_closed(), 2);
        session.close_window(4);
        session.close_window(5);
        assert_eq!(session.measured_windows_closed(), 4);
        assert_eq!(session.outcome().missed, CAL_MEASURED_BEATS - 2);
    }

    // Issue 286: the visible measurement sequence is exactly 1 through 10 in
    // order, one ordinal per audio-scheduled measured cue, with no skipped,
    // premature or repeated ordinal. Hits and closed windows never move it.
    #[test]
    fn measured_cue_ordinals_present_one_through_ten() {
        let ordinals: Vec<usize> = (CAL_PRACTICE_BEATS..CAL_PRACTICE_BEATS + CAL_MEASURED_BEATS)
            .map(measured_cue_ordinal)
            .collect();
        assert_eq!(ordinals, (1..=CAL_MEASURED_BEATS).collect::<Vec<usize>>());
    }

    #[test]
    fn outlier_rejection_is_documented_and_bounded() {
        // Seven clean taps plus one obvious accidental that still lands
        // inside the matching window.
        let mut offsets = vec![0.0; 7];
        offsets.push(250.0);
        let outcome = measured_hits(&offsets).outcome();
        assert_eq!(outcome.rejected, 1);
        assert_eq!(outcome.suggested_offset_ms, Some(0.0));
        assert!(outcome.consistent);
        // The floor keeps an unusually tight run from rejecting itself.
        let tight = measured_hits(&[10.0; CAL_MEASURED_BEATS]).outcome();
        assert_eq!(tight.rejected, 0);
        assert!(tight.consistent);
    }

    #[test]
    fn too_few_usable_beats_cannot_save_a_value() {
        let outcome = measured_hits(&[10.0; CAL_MIN_VALID_HITS - 1]).outcome();
        assert_eq!(outcome.valid, CAL_MIN_VALID_HITS - 1);
        assert!(!outcome.consistent);
        // Jitter beyond the dispersion gate is also rejected as a whole.
        let offsets: Vec<f64> = (0..CAL_MEASURED_BEATS)
            .map(|index| if index % 2 == 0 { -80.0 } else { 80.0 })
            .collect();
        let outcome = measured_hits(&offsets).outcome();
        assert!(!outcome.consistent);
        assert!(outcome.suggested_offset_ms.is_some());
    }

    #[test]
    fn median_handles_odd_and_even_samples() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 2.0, 3.0]), 2.5);
        assert_eq!(median(&[]), 0.0);
    }
}

/// The guided-latency-calibration surface. It belongs to the first-run
/// onboarding/MIDI setup page (issue 286); the duplicate metronome-popover
/// copy was removed in issue 345. It is mounted only while onboarding is open,
/// so no duplicate live regions, DOM ids or test selectors coexist. The
/// audible cue timers own the visible count-in and measurement ordinals;
/// matched hits, closed windows and statistics stay in the session and never
/// move the counters.
#[component]
pub(super) fn CalibrationSection(
    latency_ms: RwSignal<f64>,
    calibration_stage: RwSignal<CalibrationStage>,
    calibration_pulse: RwSignal<usize>,
    calibration_count_in_left: RwSignal<usize>,
    calibration_cue_number: RwSignal<usize>,
    calibration_result: RwSignal<Option<CalibrationOutcome>>,
    calibration_error: RwSignal<Option<String>>,
    start: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    apply: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    retry: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    cancel: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    reset: StoredValue<Rc<dyn Fn()>, LocalStorage>,
    save_manual: StoredValue<Rc<dyn Fn()>, LocalStorage>,
) -> impl IntoView {
    view! {
      <p class="help">"Listen to the clicks and strike your snare on each beat — or press J to follow along with the keyboard. After a four-beat count-in, ten beats are measured. This tunes the offset for your current listening setup (speakers or headphones) and MIDI input, so recalibrate when either changes. It is a practical alignment offset, not a hardware latency measurement."</p>
      <strong class="cal-value">{move || format!("{:+.0} ms",latency_ms.get())}</strong>
      <Show when=move || calibration_stage.get()==CalibrationStage::Idle && calibration_result.get().is_none()>
        <div class="button-row">
          <button on:click=move |_|{let start=start.get_value();start();}>"Start guided calibration"</button>
          <button on:click=move |_|{let reset=reset.get_value();reset();}>"Reset"</button>
        </div>
      </Show>
      <Show when=move || calibration_error.get().is_some()>
        <p class="cal-warning" role="alert">{move || calibration_error.get().unwrap_or_default()}</p>
      </Show>
      <Show when=move || matches!(calibration_stage.get(),CalibrationStage::Preparing|CalibrationStage::CountIn|CalibrationStage::Practice|CalibrationStage::Measuring)>
        <div class="cal-status" aria-live="polite">
          <span class=move || format!("cal-beat {}",if calibration_pulse.get().is_multiple_of(2){"cal-pulse-a"}else{"cal-pulse-b"})>
            {move || match calibration_stage.get(){
              CalibrationStage::CountIn=>calibration_count_in_left.get().to_string(),
              // The two settling cues are an internal measurement detail
              // (issue 286): unnumbered pulses carrying the same concise
              // instruction as the measured phase, then the measurement
              // sequence 1/10 through 10/10 driven by the cue timers.
              CalibrationStage::Practice=>"·".to_string(),
              CalibrationStage::Measuring=>calibration_cue_number.get().to_string(),
              _=>"·".to_string(),
            }}
          </span>
          <div class="cal-copy">
            <span class="cal-label">{move || match calibration_stage.get(){
              CalibrationStage::Preparing=>"Preparing audio…".to_string(),
              CalibrationStage::CountIn=>"Get ready — listen for the count-in".to_string(),
              CalibrationStage::Practice=>"Strike on each click".to_string(),
              CalibrationStage::Measuring=>format!("Calibrating {}/{}",calibration_cue_number.get(),CAL_MEASURED_BEATS),
              _=>String::new(),
            }}</span>
            <small class="help">"Strike on each click; the click is the timing reference."</small>
          </div>
          <button aria-label="Cancel calibration" on:click=move |_|{let cancel=cancel.get_value();cancel();}>"Cancel"</button>
        </div>
      </Show>
      <Show when=move || calibration_result.get().is_some()>
        <div class="cal-result">
          <Show when=move || calibration_result.get().is_some_and(|outcome|outcome.consistent)>
            <div>
              <strong class="cal-suggested">{move || {let outcome=calibration_result.get().unwrap_or_default();format!("{:+.0} ms",outcome.suggested_offset_ms.unwrap_or(0.0))}}</strong>
              <p class="help">{move || {let outcome=calibration_result.get().unwrap_or_default();format!("From {} of {} measured beats · {} missed · {} rejected as outliers · {} uncounted extra hits. Timing is consistent — apply this offset?",outcome.valid,CAL_MEASURED_BEATS,outcome.missed,outcome.rejected,outcome.extras)}}</p>
            </div>
            <div class="button-row">
              <button on:click=move |_|{let apply=apply.get_value();apply();}>"Apply offset"</button>
              <button on:click=move |_|{let retry=retry.get_value();retry();}>"Retry calibration"</button>
              <button on:click=move |_|{let cancel=cancel.get_value();cancel();}>"Cancel calibration"</button>
            </div>
          </Show>
          <Show when=move || calibration_result.get().is_some_and(|outcome|!outcome.consistent)>
            <div>
              <p class="cal-warning" role="alert">"Results inconsistent — try again."</p>
              <p class="help">{move || {let outcome=calibration_result.get().unwrap_or_default();format!("Only {} of {} measured beats were usable · {} missed · {} rejected · {} extra hits. Your saved offset is unchanged.",outcome.valid+outcome.rejected,CAL_MEASURED_BEATS,outcome.missed,outcome.rejected,outcome.extras)}}</p>
            </div>
            <div class="button-row">
              <button on:click=move |_|{let retry=retry.get_value();retry();}>"Retry calibration"</button>
              <button on:click=move |_|{let cancel=cancel.get_value();cancel();}>"Cancel calibration"</button>
            </div>
          </Show>
        </div>
      </Show>
      <label>"Manual offset"<input type="range" min="-200" max="200" step="1" prop:value=move || latency_ms.get() on:input=move |event|{latency_ms.set(event_target_value(&event).parse().unwrap_or(0.0));let save=save_manual.get_value();save();}/></label>
    }
}
