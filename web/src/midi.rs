//! MIDI setup: reference drum notes, port/envelope records and the one MIDI
//! configuration surface on the startup setup page.

use leptos::prelude::*;
use rudiment_core::practice::ScoringHit;
use rudiment_core::{Articulation, Instrument, MidiBinding};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
    sync::atomic::{AtomicBool, Ordering},
};
use wasm_bindgen::prelude::*;

use super::diagnostics::{
    DiagnosticEntry, DiagnosticSample, StampAuditSummary, format_stamp_audit_line,
    publish_ring_snapshot,
};
use super::select_midi;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReferenceDrumNote {
    pub(super) beat: f64,
    pub(super) velocity: u8,
    pub(super) instrument: Instrument,
    pub(super) articulation: Articulation,
}

pub(super) fn reference_drum_notes(
    expected: &[ScoringHit],
    start_beat: f64,
    end_beat: f64,
) -> Vec<ReferenceDrumNote> {
    let mut notes = expected
        .iter()
        .filter(|hit| hit.beat >= start_beat - 0.000_001 && hit.beat < end_beat - 0.000_001)
        .map(|hit| ReferenceDrumNote {
            beat: hit.beat,
            velocity: hit.velocity.max(1),
            instrument: hit.instrument,
            articulation: hit.articulation,
        })
        .collect::<Vec<_>>();
    notes.sort_by(|a, b| {
        a.beat
            .total_cmp(&b.beat)
            .then_with(|| (a.instrument as u8).cmp(&(b.instrument as u8)))
            .then_with(|| (a.articulation as u8).cmp(&(b.articulation as u8)))
    });
    notes.dedup_by(|later, earlier| {
        if (later.beat - earlier.beat).abs() < 0.000_001
            && later.instrument == earlier.instrument
            && later.articulation == earlier.articulation
        {
            earlier.velocity = earlier.velocity.max(later.velocity);
            true
        } else {
            false
        }
    });
    notes
}

pub(super) fn default_midi_bindings() -> Vec<MidiBinding> {
    vec![
        MidiBinding {
            note: 36,
            channel: 10,
            instrument: Instrument::Kick,
            articulation: Articulation::Center,
        },
        MidiBinding {
            note: 38,
            channel: 10,
            instrument: Instrument::Snare,
            articulation: Articulation::Center,
        },
        MidiBinding {
            note: 42,
            channel: 10,
            instrument: Instrument::ClosedHat,
            articulation: Articulation::Closed,
        },
        MidiBinding {
            note: 46,
            channel: 10,
            instrument: Instrument::OpenHat,
            articulation: Articulation::Open,
        },
    ]
}

/// Revision of the live MIDI setup used to interpret an attempt.
///
/// The port is read from the current selection (not the startup preference),
/// and the ordered note/channel mappings are included because their order and
/// contents affect classification. A changed kit or setup therefore makes
/// otherwise identical passes incomparable.
pub(super) fn input_setup_revision(
    selected_input_id: Option<&str>,
    bindings: &[MidiBinding],
) -> u64 {
    fn add(hash: &mut u64, bytes: impl IntoIterator<Item = u8>) {
        for byte in bytes {
            *hash = (*hash ^ byte as u64).wrapping_mul(0x100_0000_01b3);
        }
    }

    let mut hash = 0xcbf2_9ce4_8422_2325;
    add(&mut hash, [selected_input_id.is_some() as u8]);
    if let Some(id) = selected_input_id {
        add(&mut hash, id.bytes());
    }
    add(&mut hash, [0xff]);
    for binding in bindings {
        add(
            &mut hash,
            [
                binding.note,
                binding.channel,
                binding.instrument as u8,
                binding.articulation as u8,
            ],
        );
    }
    hash
}

pub(super) fn learned_articulation(instrument: Instrument) -> Articulation {
    match instrument {
        Instrument::Kick | Instrument::Snare => Articulation::Center,
        Instrument::ClosedHat | Instrument::PedalHat => Articulation::Closed,
        Instrument::OpenHat => Articulation::Open,
        _ => Articulation::Unspecified,
    }
}

#[cfg(test)]
mod input_setup_revision_tests {
    use super::*;

    #[test]
    fn input_setup_revision_tracks_live_port_and_mapping_changes() {
        let bindings = default_midi_bindings();
        let base = input_setup_revision(Some("kit-a"), &bindings);
        assert_ne!(base, input_setup_revision(Some("kit-b"), &bindings));
        assert_ne!(base, input_setup_revision(None, &bindings));

        let mut changed_mapping = bindings.clone();
        changed_mapping[0].note = 35;
        assert_ne!(base, input_setup_revision(Some("kit-a"), &changed_mapping));
        assert_eq!(base, input_setup_revision(Some("kit-a"), &bindings));
    }
}

pub(super) fn instrument_label(instrument: Instrument) -> &'static str {
    rudiment_core::learning::instrument_label(instrument)
}

pub(super) fn instrument_key(instrument: Instrument) -> &'static str {
    match instrument {
        Instrument::Kick => "kick",
        Instrument::Snare => "snare",
        Instrument::ClosedHat => "closed_hat",
        Instrument::OpenHat => "open_hat",
        Instrument::PedalHat => "pedal_hat",
        Instrument::Ride => "ride",
        Instrument::Crash => "crash",
        Instrument::Tom => "tom",
        Instrument::Tom1 => "tom1",
        Instrument::Tom2 => "tom2",
        Instrument::Tom3 => "tom3",
        Instrument::OtherPercussion => "other_percussion",
        Instrument::Unknown => "unknown",
    }
}

pub(super) fn articulation_key(articulation: Articulation) -> &'static str {
    match articulation {
        Articulation::Unspecified => "unspecified",
        Articulation::Center => "center",
        Articulation::Rim => "rim",
        Articulation::Closed => "closed",
        Articulation::Open => "open",
        Articulation::Pedal => "pedal",
        Articulation::SnareWiresOn => "snare_wires_on",
        Articulation::SnareWiresOff => "snare_wires_off",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct MidiPort {
    pub(super) id: String,
    pub(super) name: String,
    manufacturer: String,
    state: String,
    connection: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct MidiEnvelope {
    pub(super) kind: String,
    #[serde(default)]
    pub(super) ports: Vec<MidiPort>,
    pub(super) selected_id: Option<String>,
    pub(super) permission: Option<String>,
    pub(super) error: Option<String>,
    #[serde(rename = "type")]
    pub(super) message_type: Option<String>,
    pub(super) note: Option<u8>,
    pub(super) velocity: Option<u8>,
    pub(super) channel: Option<u8>,
    #[serde(default)]
    pub(super) timestamp: Option<f64>,
    /// performance.now() taken by the bridge the moment the wrapper delivered
    /// the message; absent when an older bridge does not send it.
    #[serde(default)]
    pub(super) receipt_ms: Option<f64>,
    /// WebMidi.js wrapper version reported by the bridge's state message.
    #[serde(default)]
    pub(super) wrapper_version: Option<String>,
    #[serde(default)]
    pub(super) raw_bytes: Vec<u8>,
    pub(super) input_id: Option<String>,
    pub(super) input_name: Option<String>,
    pub(super) disconnected_id: Option<String>,
}

/// A pending MIDI Learn target belongs to the setup surface that armed it.
/// Closing setup must disarm it so a later ordinary hit cannot silently
/// rewrite a mapping (issue 310).
pub(super) fn midi_learn_disarmed_by_close(previous: bool, current: bool) -> bool {
    previous && !current
}

/// The one MIDI configuration surface on the startup setup page. It renders
/// the connection state, device selection, pad mapping and diagnostics, and
/// can retry the connection.
#[component]
pub(super) fn MidiConfigSection(
    midi_status: RwSignal<String>,
    midi_ports: RwSignal<Vec<MidiPort>>,
    selected_midi: RwSignal<Option<String>>,
    midi_learn: RwSignal<Option<Instrument>>,
    midi_bindings: RwSignal<Vec<MidiBinding>>,
    diagnostics: RwSignal<Vec<DiagnosticEntry>>,
    stamp_audit: RwSignal<Option<StampAuditSummary>>,
    midi_wrapper_version: RwSignal<Option<String>>,
    diagnostics_ring: Rc<RefCell<VecDeque<DiagnosticSample>>>,
    diagnostics_observers: RwSignal<usize>,
    surface_open: RwSignal<bool>,
    connect: Rc<dyn Fn()>,
) -> impl IntoView {
    let connect_retry = connect.clone();
    // This section's diagnostics view only observes while its containing
    // surface (the startup setup page) is open and the diagnostics
    // disclosure is expanded. The shared observer count gates the reactive
    // publication in the MIDI callback; when observation starts, the visible
    // list is seeded from the bounded non-reactive ring so reopening shows the
    // traffic received while every view was hidden.
    let details_open = RwSignal::new(false);
    let observing_view = RwSignal::new(false);
    let observing = Arc::new(AtomicBool::new(false));
    Effect::new({
        let observing = observing.clone();
        move |_| {
            let shown = surface_open.get() && details_open.get();
            if observing.load(Ordering::Relaxed) != shown {
                observing.store(shown, Ordering::Relaxed);
                observing_view.set(shown);
                diagnostics_observers.update(|count| {
                    if shown {
                        *count += 1;
                    } else {
                        *count = count.saturating_sub(1);
                    }
                });
                if shown {
                    publish_ring_snapshot(
                        &diagnostics,
                        &stamp_audit,
                        &mut diagnostics_ring.borrow_mut(),
                    );
                }
            }
        }
    });
    on_cleanup({
        let observing = observing.clone();
        move || {
            if observing.swap(false, Ordering::Relaxed) {
                diagnostics_observers.update(|count| *count = count.saturating_sub(1));
            }
        }
    });
    view! {
      <div class="midi-config">
        <p class="midi-state">{move || midi_status.get()}</p>
        <button class="midi-retry" on:click=move |_|connect_retry()>"Retry connection"</button>
        <label class=move || if midi_ports.get().is_empty(){"hidden"}else{""}>"Input device"<select prop:value=move || selected_midi.get().unwrap_or_default() on:change=move |event|select_midi(&event_target_value(&event))><option value="" disabled=true hidden=true>"Choose a MIDI input"</option>{move || midi_ports.get().into_iter().map(|port|view!{<option value=port.id.clone()>{format!("{} · {}",port.manufacturer,port.name)}</option>}).collect_view()}</select></label>
        <div class="learn-card midi-mapping-card">
          <strong>{move || midi_learn.get().map(|instrument|format!("Hit your {} now…",instrument_label(instrument))).unwrap_or_else(||"Quick MIDI Learn".into())}</strong>
          <p class="help">"Map each pad independently. Unchanged General MIDI notes remain available as fallbacks."</p>
          <For
            each=move || vec![Instrument::Kick,Instrument::Snare,Instrument::ClosedHat,Instrument::OpenHat,Instrument::Tom1,Instrument::Tom2,Instrument::Tom3,Instrument::Crash,Instrument::Ride]
            key=|instrument|*instrument as u8
            children=move |instrument|{
              view!{
                <div class="midi-mapping-row">
                  <span>{move || midi_bindings.get().iter().find(|binding|binding.instrument==instrument).map(|binding|format!("{} · note {}, channel {}",instrument_label(instrument),binding.note,binding.channel)).unwrap_or_else(||format!("{} · General MIDI",instrument_label(instrument)))}</span>
                  <button aria-label=format!("Learn {}",instrument_label(instrument)) on:click=move |_|{
                    midi_learn.set(Some(instrument));
                  }>{move || if midi_learn.get()==Some(instrument){"Listening…"}else{"Learn"}}</button>
                </div>
              }
            }
          />
        </div>
        <details class="midi-diagnostics" on:toggle=move |event|{let open=event.target().and_then(|target|target.dyn_into::<web_sys::HtmlDetailsElement>().ok()).map(|details|details.open()).unwrap_or(false);details_open.set(open);}><summary>"MIDI diagnostics"</summary><div class="diagnostics">{move || if !observing_view.get()||diagnostics.get().is_empty(){view!{<p>"No MIDI messages received yet."</p>}.into_any()}else{view!{<p class="midi-stamp-audit">{move || format_stamp_audit_line(midi_wrapper_version.get().as_deref(), stamp_audit.get())}</p><For each=move || diagnostics.get() key=|entry|entry.id children=move |entry|view!{<code>{entry.line.clone()}</code>}/>}.into_any()}}</div></details>
      </div>
    }
}
