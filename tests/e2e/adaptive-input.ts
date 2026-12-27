import type { Page } from '@playwright/test';

/**
 * Plays a deliberately incomplete attempt stream on the authoritative audio
 * clock: on every other quarter-note it dispatches one snare hit, so each pass
 * keeps real matched hits while missing the rest.
 *
 * Coach C04 treats a silent attempt as missing input and never lowers tempo or
 * claims progress for it. Specs that need the ordinary difficulty adaptation
 * (tempo reduction, focused-bar remediation) must therefore supply usable but
 * difficult performance evidence instead of playing nothing.
 */
export async function startIncompleteHitter(page: Page): Promise<void> {
  await page.evaluate(() => {
    const runtime = window as unknown as {
      rudiment?: { currentAudioBeat?(): number };
      __adaptiveHitter?: { running: boolean; lastBeat: number };
    };
    const state = { running: true, lastBeat: -1 };
    runtime.__adaptiveHitter = state;
    const tick = () => {
      if (!state.running) return;
      const raw = runtime.rudiment?.currentAudioBeat?.() ?? Number.NaN;
      if (Number.isFinite(raw) && raw >= 0) {
        // A new pass restarts the beat count; do not suppress its first hits.
        if (raw + 0.5 < state.lastBeat) state.lastBeat = -1;
        const beat = Math.floor(raw);
        if (beat > state.lastBeat) {
          state.lastBeat = beat;
          if (beat % 2 === 0) {
            window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
          }
        }
      }
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
}

/** Stops a hitter started by {@link startIncompleteHitter}. */
export async function stopIncompleteHitter(page: Page): Promise<void> {
  await page.evaluate(() => {
    const runtime = window as unknown as { __adaptiveHitter?: { running: boolean } };
    if (runtime.__adaptiveHitter) runtime.__adaptiveHitter.running = false;
  });
}

/**
 * Plays a bounded keyboard pattern on the authoritative audio clock: on every
 * `everyBeats`-th whole beat it dispatches one `key` down event, for at most
 * `limit` hits. It drives real scoring input (for example a wrong-instrument
 * kick, or a single matched snare) without pretending to be a full pass.
 */
export async function startKeyboardHitter(
  page: Page,
  { key, everyBeats = 1, limit = Number.POSITIVE_INFINITY }: { key: string; everyBeats?: number; limit?: number },
): Promise<void> {
  await page.evaluate(
    ({ key, everyBeats, limit }) => {
      const runtime = window as unknown as {
        rudiment?: { currentAudioBeat?(): number };
        __adaptivePatternHitter?: { running: boolean; lastBeat: number; hits: number };
      };
      const state = { running: true, lastBeat: -1, hits: 0 };
      runtime.__adaptivePatternHitter = state;
      const tick = () => {
        if (!state.running || state.hits >= limit) return;
        const raw = runtime.rudiment?.currentAudioBeat?.() ?? Number.NaN;
        // Wait until the transport has actually advanced: a hit dispatched at
        // beat zero before playback starts is lost, and a bounded hitter that
        // already stopped would then never send another one.
        if (Number.isFinite(raw) && raw > 0) {
          // A new pass restarts the beat count; do not suppress its first hit.
          if (raw + 0.5 < state.lastBeat) state.lastBeat = -1;
          const beat = Math.floor(raw);
          if (beat > state.lastBeat) {
            state.lastBeat = beat;
            // A loaded frame loop can reach a beat long after its onset. A hit
            // that far behind is scored as a miss and proves nothing about
            // matching, so skip that beat and aim at the next one.
            if (raw - beat > 0.2) {
              requestAnimationFrame(tick);
              return;
            }
            if (beat % everyBeats === 0) {
              state.hits += 1;
              window.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
            }
          }
        }
        requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
    },
    { key, everyBeats, limit },
  );
}

/**
 * Installs a scripted Web MIDI input so a run can be started by a real drum
 * hit (rather than the Start button). Call {@link dispatchMidiHit} afterwards.
 * `storageKey` lets a spec install a second independent input; the default
 * keeps the shared `__adaptiveMidiInput` contract.
 */
export async function installMidiDrumInput(
  page: Page,
  storageKey = '__adaptiveMidiInput',
  additionalInputIds: string[] = [],
): Promise<void> {
  await page.addInitScript(({ storageKey, additionalInputIds }) => {
    const makeInput = (id: string, name: string) => {
      const port = {
        id,
        name,
        manufacturer: 'Rudiment',
        type: 'input',
        state: 'connected',
        connection: 'open',
        onmidimessage: null as ((event: { data: Uint8Array; timeStamp: number }) => void) | null,
        onstatechange: null,
        open: async () => port,
        close: async () => port,
        addEventListener: () => {},
        removeEventListener: () => {},
        dispatch(data: number[], timestamp = performance.now()) {
          port.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp });
        },
      };
      return port;
    };
    const input = makeInput('adaptive-kit', 'Adaptive Kit');
    const inputs = [input, ...additionalInputIds.map((id) => makeInput(id, id))];
    const access = {
      inputs: new Map(inputs.map((port) => [port.id, port])),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
      addEventListener: () => {},
      removeEventListener: () => {},
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: async () => access,
    });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { [storageKey]: input, [`${storageKey}Access`]: access });
  }, { storageKey, additionalInputIds });
}

/** Delivers one scripted MIDI hit through {@link installMidiDrumInput}. */
export async function dispatchMidiHit(page: Page, data = [0x99, 38, 100]): Promise<void> {
  await page.evaluate((hit) => {
    (window as unknown as { __adaptiveMidiInput: { dispatch(data: number[]): void } }).__adaptiveMidiInput.dispatch(
      hit,
    );
  }, data);
}
