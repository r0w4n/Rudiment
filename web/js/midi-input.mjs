// Web MIDI device discovery, selection and listener lifecycle. The bridge
// supplies its performance profile so message receipt timing participates in
// the same diagnostics without this module depending on bridge.js.

import { WebMidi } from 'webmidi';

const MIDI_INPUT_ID_KEY = 'rudiment-midi-input';
const MIDI_INPUT_IDENTITY_KEY = 'rudiment-midi-input-identity';

export function createMidiInput({ performanceProfile }) {
  // Keep the saved preference snapshot for onboarding's missing-device
  // detection. Runtime comparison evidence uses selectedMidiInputId below.
  const initiallyConfiguredMidiInputId = (() => {
    try {
      return localStorage.getItem(MIDI_INPUT_ID_KEY);
    } catch {
      return null;
    }
  })();
  let selectedInput = null, midiCallback = null, midiBound = false;
  const portInfo = input => ({ id: input.id, name: input.name || 'Unnamed MIDI input', manufacturer: input.manufacturer || 'Unknown manufacturer', state: input.state, connection: input.connection });
  const connectedMidiInputs = () => WebMidi.inputs.filter(input => input.state === 'connected' && input.connection === 'open');

  function rememberMidiInput(input) {
    if (!input) return;
    localStorage.setItem(MIDI_INPUT_ID_KEY, input.id);
    localStorage.setItem(MIDI_INPUT_IDENTITY_KEY, JSON.stringify({ name: input.name || '', manufacturer: input.manufacturer || '' }));
  }

  function rememberedMidiIdentity() {
    try { return JSON.parse(localStorage.getItem(MIDI_INPUT_IDENTITY_KEY) || 'null'); } catch { return null; }
  }

  function sendMidiState(extra = {}) {
    midiCallback?.({ kind: 'state', ports: WebMidi.enabled ? WebMidi.inputs.map(portInfo) : [], selectedId: selectedInput?.id || null, wrapperVersion: typeof WebMidi.version === 'string' ? WebMidi.version : null, ...extra });
  }

  function bindMidiInputs() {
    if (!WebMidi.enabled) return;
    for (const input of WebMidi.inputs) {
      input.removeListener('midimessage');
      input.addListener('midimessage', event => {
        // Receipt time is taken before any wrapper or envelope work so the app
        // can compare the wrapper's own event.timestamp against the
        // performance clock it arrived on. This is diagnostics only: scoring
        // still consumes event.timestamp unchanged.
        const receiptMs = performance.now();
        const profileStart = performanceProfile.enabled ? performance.now() : 0;
        // Never merge multiple kits implicitly. With no selected port, input
        // is deliberately silent until the user chooses one.
        if (!selectedInput || selectedInput.id !== input.id) return;
        const raw = Array.from(event.rawData || []), status = raw[0] || 0, data1 = raw[1] || 0, data2 = raw[2] || 0, command = status & 0xf0, channel = (status & 0x0f) + 1;
        const type = command === 0x90 ? (data2 === 0 ? 'note_off' : 'note_on') : command === 0x80 ? 'note_off' : command === 0xb0 ? 'cc' : 'other';
        midiCallback?.({ kind: 'message', type, note: data1, velocity: data2, channel, timestamp: event.timestamp, receiptMs, rawBytes: raw, inputId: input.id, inputName: input.name || 'MIDI input' });
        performanceProfile.record('midi_callback_ms', performance.now() - profileStart);
      });
    }
  }

  function choosePreferredInput() {
    const inputs = connectedMidiInputs();
    const savedId = localStorage.getItem(MIDI_INPUT_ID_KEY), savedIdentity = rememberedMidiIdentity();
    const identityMatches = savedIdentity ? inputs.filter(input => (input.name || '') === savedIdentity.name && (input.manufacturer || '') === savedIdentity.manufacturer) : [];
    selectedInput = inputs.find(input => input.id === savedId)
      || (identityMatches.length === 1 ? identityMatches[0] : null)
      || (selectedInput && inputs.find(input => input.id === selectedInput.id))
      || (inputs.length === 1 ? inputs[0] : null)
      || null;
    rememberMidiInput(selectedInput);
  }

  function bindMidiLifecycle() {
    if (midiBound) return;
    WebMidi.addListener('connected', event => {
      if (event.port?.type !== 'input') return;
      bindMidiInputs(); choosePreferredInput(); sendMidiState({ permission: 'granted', reconnected: true });
    });
    WebMidi.addListener('disconnected', event => {
      if (event.port?.type !== 'input') return;
      const selectedDisconnected = event.port.id === selectedInput?.id;
      if (selectedDisconnected) selectedInput = null;
      bindMidiInputs(); choosePreferredInput(); sendMidiState({ disconnectedId: selectedDisconnected ? event.port.id : null, permission: 'granted' });
    });
    midiBound = true;
  }

  async function connectMidi(callback) {
    midiCallback = callback;
    try {
      if (!WebMidi.enabled) await WebMidi.enable({ sysex: false });
      bindMidiLifecycle(); bindMidiInputs(); choosePreferredInput(); sendMidiState({ permission: 'granted' });
    } catch (error) { sendMidiState({ error: error?.message || 'MIDI permission was denied.', permission: 'denied' }); }
  }

  async function autoConnectMidi(callback) {
    midiCallback = callback;
    if (!navigator.requestMIDIAccess) { sendMidiState({ permission: 'unsupported' }); return; }
    await connectMidi(callback);
  }

  function selectMidi(id) {
    selectedInput = connectedMidiInputs().find(input => input.id === id) || null;
    rememberMidiInput(selectedInput);
    sendMidiState({ permission: 'granted' });
  }

  return {
    MIDI_INPUT_ID_KEY,
    MIDI_INPUT_IDENTITY_KEY,
    initiallyConfiguredMidiInputId,
    selectedMidiInputId: () => selectedInput?.id || null,
    connectMidi,
    autoConnectMidi,
    selectMidi,
  };
}
