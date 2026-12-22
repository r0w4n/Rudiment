//! MIDI diagnostics: the bounded recent-message ring, its stamp-domain audit
//! and the keyed projection rendered by the setup page.

use js_sys::Function;
use leptos::prelude::*;
use serde::Deserialize;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
};
use wasm_bindgen::{JsCast, prelude::*};

use super::performance_now_ms;

// Runtime state of the bridge's session-only diagnostic switches, seeded
// once on mount; camelCase matches the bridge's `diagnosticsSnapshot()` keys.
#[derive(Debug, Clone, Copy, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct DiagnosticsSnapshot {
    pub(super) reference_overlay: bool,
    pub(super) visual_feedback: bool,
    pub(super) metronome_visual: bool,
    pub(super) metronome_pulses: bool,
    pub(super) state_tick: bool,
    pub(super) auto_scroll: bool,
    #[serde(default)]
    pub(super) highway_disabled: bool,
    pub(super) perf_counters: bool,
}

/// Bounded length of the recent-message ring that feeds the MIDI diagnostics
/// list, matching the previously published list length.
pub(super) const DIAGNOSTICS_RING_LEN: usize = 12;
/// Lowest rate at which the visible MIDI diagnostics list is republished
/// while messages stream in, so a burst coalesces into few reactive sets.
const DIAGNOSTICS_MIN_PUBLISH_INTERVAL_MS: f64 = 100.0;

/// Delivery-policy outcome recorded after scoring handled a hit behind the
/// confirmed frontier: either it was recovered for an unconfirmed note or
/// quarantined. Diagnostics only: nothing here changes scoring.
#[derive(Clone, Copy)]
pub(super) struct DeliveryNote {
    pub(super) recovered: bool,
    pub(super) event_ms: f64,
    pub(super) watermark_ms: f64,
    pub(super) instrument: &'static str,
}

/// One raw MIDI message retained for the MIDI diagnostics list. The sample is
/// stored structurally so a hidden diagnostics view can keep recent traffic in
/// a bounded non-reactive ring without formatting strings, publishing
/// reactively or mutating the DOM; lines are only formatted when a view
/// actually observes.
#[derive(Clone)]
pub(super) struct DiagnosticSample {
    pub(super) id: u64,
    /// The wrapper's own event timestamp, as delivered; `None` when the
    /// wrapper provided no timestamp at all.
    pub(super) timestamp: Option<f64>,
    /// performance.now() taken by the bridge when the message arrived.
    pub(super) receipt_ms: Option<f64>,
    pub(super) message_type: String,
    pub(super) channel: u8,
    pub(super) note: u8,
    pub(super) velocity: u8,
    pub(super) raw: Vec<u8>,
    /// Set when the scorer recovered or quarantined this event behind the
    /// watermark (issue 376/416): the event time, watermark and instrument
    /// make the delivery measurable without treating it as a scoring failure.
    pub(super) delivery: Option<DeliveryNote>,
}

/// A wrapper timestamp at least this far from the receipt performance clock
/// cannot be a performance-origin stamp for a live drum hit; it points at a
/// different time domain (for example an epoch-based native stamp) and must
/// be surfaced, not silently trusted by forensics.
pub(super) const FOREIGN_STAMP_DOMAIN_MS: f64 = 60_000.0;
/// Receipt intervals at or below this mark one delivery burst: the wrapper
/// handed several buffered messages to the callback inside the same wake-up.
const DELIVERY_BURST_GAP_MS: f64 = 1.0;

/// Classification of a wrapper timestamp against the performance-clock
/// receipt time, used by the diagnostics audit only. Scoring keeps consuming
/// the wrapper stamp unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StampDomain {
    /// Stamp sits on the performance clock near its receipt time.
    InDomain,
    /// Stamp is far from the receipt clock: likely a foreign time domain.
    Foreign,
    /// Stamp was delivered but is not a finite number.
    NonFinite,
    /// The wrapper delivered no timestamp at all.
    Missing,
    /// No receipt time is available (bridge without `receiptMs`).
    Unknown,
}

pub(super) fn wrapper_stamp_domain(stamp: Option<f64>, receipt: Option<f64>) -> StampDomain {
    let Some(stamp) = stamp else {
        return StampDomain::Missing;
    };
    if !stamp.is_finite() {
        return StampDomain::NonFinite;
    }
    let Some(receipt) = receipt else {
        return StampDomain::Unknown;
    };
    if (receipt - stamp).abs() > FOREIGN_STAMP_DOMAIN_MS {
        StampDomain::Foreign
    } else {
        StampDomain::InDomain
    }
}

/// Delivery delay implied by the wrapper stamp: receipt clock minus the
/// wrapper's own event time. `None` when either side is missing or the stamp
/// is not finite.
fn receipt_delay_ms(sample: &DiagnosticSample) -> Option<f64> {
    let stamp = sample.timestamp?;
    if !stamp.is_finite() {
        return None;
    }
    Some(sample.receipt_ms? - stamp)
}

impl DiagnosticSample {
    pub(super) fn line(&self) -> String {
        let stamp = match self.timestamp {
            Some(stamp) => format!("{stamp:.3} ms"),
            None => "stamp missing".to_string(),
        };
        let mut line = format!(
            "{} · {} ch{} · note {} · velocity {} · raw {:?}",
            stamp, self.message_type, self.channel, self.note, self.velocity, self.raw
        );
        if let Some(delay) = receipt_delay_ms(self) {
            line.push_str(&format!(" · Δreceipt {delay:+.3} ms"));
            if wrapper_stamp_domain(self.timestamp, self.receipt_ms) == StampDomain::Foreign {
                line.push_str(" · ⚠ stamp-domain");
            }
        }
        if let Some(note) = self.delivery {
            if note.recovered {
                line.push_str(&format!(
                    " · recovered {} event {:.3} ms · watermark {:.3} ms",
                    note.instrument, note.event_ms, note.watermark_ms
                ));
            } else {
                line.push_str(&format!(
                    " · ⚠ quarantined {} event {:.3} ms · watermark {:.3} ms",
                    note.instrument, note.event_ms, note.watermark_ms
                ));
            }
        }
        line
    }
}

/// Ring-level audit of the recent wrapper stamps: monotonicity violations,
/// delivery bursts and the largest observed receipt delay. The audit only
/// describes the bounded recent window; it never changes scoring.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct StampAuditSummary {
    pub(super) samples: usize,
    pub(super) missing_stamps: usize,
    pub(super) non_finite_stamps: usize,
    pub(super) foreign_domain_stamps: usize,
    pub(super) nonmonotonic_stamps: usize,
    pub(super) burst_runs: usize,
    pub(super) largest_burst: usize,
    pub(super) max_receipt_delay_ms: Option<f64>,
    /// Hits recovered from late delivery in the same recent window.
    pub(super) recovered: usize,
    /// Hits quarantined as late delivery in the same recent window.
    pub(super) quarantined: usize,
}

impl StampAuditSummary {
    fn line(&self) -> String {
        let mut line = format!(
            "{} stamps · missing {} · non-finite {} · foreign-domain {} · nonmonotonic {} · bursts {}",
            self.samples,
            self.missing_stamps,
            self.non_finite_stamps,
            self.foreign_domain_stamps,
            self.nonmonotonic_stamps,
            self.burst_runs,
        );
        if self.burst_runs > 0 {
            line.push_str(&format!(" (max {})", self.largest_burst));
        }
        line.push_str(&match self.max_receipt_delay_ms {
            Some(delay) => format!(" · max Δreceipt {delay:+.3} ms"),
            None => " · max Δreceipt n/a".to_string(),
        });
        if self.recovered > 0 {
            line.push_str(&format!(" · recovered {}", self.recovered));
        }
        if self.quarantined > 0 {
            line.push_str(&format!(" · quarantined {}", self.quarantined));
        }
        line
    }
}

/// Count stamps that go backwards in arrival order. Equal stamps are allowed;
/// only a strictly earlier finite stamp than the previous finite one counts,
/// so missing and non-finite stamps do not create phantom violations.
fn nonmonotonic_stamp_count(samples: &[DiagnosticSample]) -> usize {
    let mut previous: Option<f64> = None;
    let mut violations = 0;
    for sample in samples {
        let Some(stamp) = sample.timestamp else {
            continue;
        };
        if !stamp.is_finite() {
            previous = None;
            continue;
        }
        if let Some(previous_stamp) = previous
            && stamp + 0.001 < previous_stamp
        {
            violations += 1;
        }
        previous = Some(stamp);
    }
    violations
}

/// Delivery bursts as (run count, largest run): a maximal run of consecutive
/// samples whose receipt times are at most `max_gap_ms` apart. A missing
/// receipt ends the current run.
fn delivery_burst_runs(samples: &[DiagnosticSample], max_gap_ms: f64) -> (usize, usize) {
    let mut runs = 0;
    let mut largest = 0;
    let mut run_length = 1usize;
    let mut run_open = false;
    for pair in samples.windows(2) {
        let (Some(previous), Some(current)) = (pair[0].receipt_ms, pair[1].receipt_ms) else {
            if run_open {
                largest = largest.max(run_length);
                run_open = false;
            }
            run_length = 1;
            continue;
        };
        if current - previous <= max_gap_ms && current >= previous {
            run_length += 1;
            if !run_open {
                runs += 1;
                run_open = true;
            }
        } else {
            if run_open {
                largest = largest.max(run_length);
                run_open = false;
            }
            run_length = 1;
        }
    }
    if run_open {
        largest = largest.max(run_length);
    }
    (runs, largest)
}

pub(super) fn stamp_audit_summary(samples: &[DiagnosticSample]) -> StampAuditSummary {
    let mut missing = 0;
    let mut non_finite = 0;
    let mut foreign = 0;
    let mut max_delay: Option<f64> = None;
    let mut recovered = 0;
    let mut quarantined = 0;
    for sample in samples {
        if let Some(delivery) = sample.delivery {
            if delivery.recovered {
                recovered += 1;
            } else {
                quarantined += 1;
            }
        }
        match wrapper_stamp_domain(sample.timestamp, sample.receipt_ms) {
            StampDomain::Missing => missing += 1,
            StampDomain::NonFinite => non_finite += 1,
            StampDomain::Foreign => foreign += 1,
            StampDomain::InDomain | StampDomain::Unknown => {}
        }
        if let Some(delay) = receipt_delay_ms(sample) {
            max_delay = Some(max_delay.map_or(delay, |previous| previous.max(delay)));
        }
    }
    let (burst_runs, largest_burst) = delivery_burst_runs(samples, DELIVERY_BURST_GAP_MS);
    StampAuditSummary {
        samples: samples.len(),
        missing_stamps: missing,
        non_finite_stamps: non_finite,
        foreign_domain_stamps: foreign,
        nonmonotonic_stamps: nonmonotonic_stamp_count(samples),
        burst_runs,
        largest_burst,
        max_receipt_delay_ms: max_delay,
        recovered,
        quarantined,
    }
}

/// One rendered row of the visible diagnostics list, keyed by the stable
/// sample id so keyed rows are inserted and removed instead of re-rendered.
#[derive(Clone, PartialEq)]
pub(super) struct DiagnosticEntry {
    pub(super) id: u64,
    pub(super) line: String,
}

/// Append a sample to the bounded non-reactive ring, assigning it a stable,
/// monotonically increasing key for the keyed visible list.
pub(super) fn push_diagnostic_sample(
    ring: &mut VecDeque<DiagnosticSample>,
    next_id: &Cell<u64>,
    sample: DiagnosticSample,
) {
    let id = next_id.get();
    next_id.set(id + 1);
    ring.push_back(DiagnosticSample { id, ..sample });
    while ring.len() > DIAGNOSTICS_RING_LEN {
        ring.pop_front();
    }
}

/// The reactive diagnostics list, newest first, keyed by the stable sample id.
pub(super) fn diagnostics_entries_from_ring(
    ring: &VecDeque<DiagnosticSample>,
) -> Vec<DiagnosticEntry> {
    ring.iter()
        .rev()
        .map(|sample| DiagnosticEntry {
            id: sample.id,
            line: sample.line(),
        })
        .collect()
}

/// Publish the ring into the visible diagnostics list at a bounded rate: an
/// immediate reactive set when the last publication is old enough, otherwise
/// one coalesced trailing flush for the whole burst. While no diagnostics view
/// observes, callers never reach this function, so no reactive publication
/// happens for hidden views.
pub(super) fn publish_diagnostics(
    diagnostics: &RwSignal<Vec<DiagnosticEntry>>,
    stamp_audit: &RwSignal<Option<StampAuditSummary>>,
    ring: &RefCell<VecDeque<DiagnosticSample>>,
    last_publish_ms: &Cell<f64>,
    flush_pending: &Cell<bool>,
    flush: &Closure<dyn Fn()>,
) {
    let now = performance_now_ms();
    if now - last_publish_ms.get() >= DIAGNOSTICS_MIN_PUBLISH_INTERVAL_MS {
        last_publish_ms.set(now);
        publish_ring_snapshot(diagnostics, stamp_audit, &mut ring.borrow_mut());
        return;
    }
    if flush_pending.get() {
        return;
    }
    flush_pending.set(true);
    let delay = (DIAGNOSTICS_MIN_PUBLISH_INTERVAL_MS - (now - last_publish_ms.get())).max(0.0);
    if let Some(window) = web_sys::window() {
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            flush.as_ref().unchecked_ref::<Function>(),
            delay.round() as i32,
        );
    } else {
        // No window available: publish synchronously rather than losing the
        // burst. This path never runs in a browser.
        flush_pending.set(false);
        publish_ring_snapshot(diagnostics, stamp_audit, &mut ring.borrow_mut());
    }
}

/// Publish one ring snapshot: the keyed visible list and the stamp audit
/// summary derived from exactly the same samples, so the rendered audit line
/// can never describe a different window than the visible rows.
pub(super) fn publish_ring_snapshot(
    diagnostics: &RwSignal<Vec<DiagnosticEntry>>,
    stamp_audit: &RwSignal<Option<StampAuditSummary>>,
    ring: &mut VecDeque<DiagnosticSample>,
) {
    diagnostics.set(diagnostics_entries_from_ring(&*ring));
    stamp_audit.set(Some(stamp_audit_summary(ring.make_contiguous())));
}

/// Diagnostics line combining the wrapper version recorded from the bridge's
/// state message with the recent stamp audit summary.
pub(super) fn format_stamp_audit_line(
    wrapper_version: Option<&str>,
    summary: Option<StampAuditSummary>,
) -> String {
    let mut line = match wrapper_version {
        Some(version) => format!("WebMidi.js {version}"),
        None => "wrapper version unknown".to_string(),
    };
    line.push_str(&match summary {
        Some(summary) => format!(" · {}", summary.line()),
        None => " · stamp audit unavailable".to_string(),
    });
    line
}
