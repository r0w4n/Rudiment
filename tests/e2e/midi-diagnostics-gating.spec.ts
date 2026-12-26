import { test, expect } from './fixtures';

// MIDI diagnostics must stay dormant while every diagnostics view is hidden:
// no diagnostic-list DOM mutation, no reactive publication, and no extra
// formatting while raw messages stream in. Musical messages (note-on scoring)
// must never be discarded for that. Reopening the view must show the traffic
// received while it was hidden, bounded to the ring length.

const MIDI_ENVIRONMENT = () => {
  const input = {
    id: 'fake-kit-1', name: 'Acceptance Kit', manufacturer: 'Rudiment Test', type: 'input',
    state: 'connected', connection: 'open',
    onmidimessage: null as null | ((event: unknown) => void), onstatechange: null as null | ((event: unknown) => void),
    open: async () => input, close: async () => input,
    addEventListener: () => {}, removeEventListener: () => {},
    dispatch: (data: number[], timestamp = performance.now()) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
  };
  const access = {
    inputs: new Map([[input.id, input]]), outputs: new Map(), sysexEnabled: false,
    onstatechange: null as null | ((event: unknown) => void),
    addEventListener: () => {}, removeEventListener: () => {},
  };
  Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
  Object.defineProperty(navigator, 'permissions', { configurable: true, value: { query: async () => ({ state: 'prompt', onchange: null }) } });
  Object.assign(window, { __rudimentFakeInput: input });
};

const openDiagnostics = async (page: import('@playwright/test').Page) => {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByText('MIDI diagnostics').click();
  await expect(page.locator('#onboarding .diagnostics code').first()).toBeVisible();
};

test('hidden MIDI diagnostics perform no diagnostic-list mutations while messages stream', async ({ page }) => {
  await page.addInitScript(MIDI_ENVIRONMENT);
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Acceptance Kit · connected');

  const startsDelta = async (body: (input: { dispatch(data: number[], timestamp?: number): void }) => void, settle = 300) =>
    page.evaluate(async ({ bodySource, settle }) => {
      const input = (window as unknown as { __rudimentFakeInput: { dispatch(data: number[], timestamp?: number): void } }).__rudimentFakeInput;
      const audioDiagnostics = () => (window as unknown as { rudiment: { audioDiagnostics(): { snareStarts: number } } }).rudiment.audioDiagnostics();
      const startsBefore = audioDiagnostics().snareStarts;
      (0, eval)(bodySource)(input);
      await new Promise(resolve => setTimeout(resolve, settle));
      return audioDiagnostics().snareStarts - startsBefore;
    }, { bodySource: `(${body.toString()})`, settle });

  // Calibrate how many audio starts one note-on produces in this build, so
  // the assertion below is relative and stays exact.
  const perNoteOn = await startsDelta(input => input.dispatch([0x99, 38, 100]));
  expect(perNoteOn).toBeGreaterThan(0);

  // A mixed burst of note-on/off and control-change messages with the drawer
  // closed must not mutate either diagnostics view (drawer or modal), while
  // the note-ons still reach the scoring pipeline and the non-attacks stay
  // filtered out of scoring.
  const hidden = await page.evaluate(async ({ dispatchSource, perNoteOn }) => {
    const input = (window as unknown as { __rudimentFakeInput: { dispatch(data: number[], timestamp?: number): void } }).__rudimentFakeInput;
    const observers: MutationObserver[] = [];
    let mutations = 0;
    const record = (root: Element) => {
      const observer = new MutationObserver(records => { mutations += records.length; });
      observer.observe(root, { childList: true, subtree: true, characterData: true });
      observers.push(observer);
    };
    // Both hidden diagnostics consumers.
    document.querySelectorAll('.diagnostics').forEach(record);
    const audioDiagnostics = () => (window as unknown as { rudiment: { audioDiagnostics(): { snareStarts: number } } }).rudiment.audioDiagnostics();
    const startsBefore = audioDiagnostics().snareStarts;
    for (let index = 0; index < 20; index += 1) {
      input.dispatch([0x99, 38, 100]);
      input.dispatch([0x89, 38, 0]);
      input.dispatch([0xb9, 4, 90]);
    }
    await new Promise(resolve => setTimeout(resolve, 400));
    observers.forEach(observer => observer.disconnect());
    return { mutations, scoredHits: audioDiagnostics().snareStarts - startsBefore, perNoteOn };
  }, { dispatchSource: '', perNoteOn });
  expect(hidden.mutations).toBe(0);
  expect(hidden.scoredHits).toBe(20 * perNoteOn);

  // Control-change and note-off traffic alone never reaches scoring.
  const nonAttacks = await startsDelta(input => {
    for (let index = 0; index < 20; index += 1) {
      input.dispatch([0x89, 38, 0]);
      input.dispatch([0xb9, 4, 90]);
    }
  });
  expect(nonAttacks).toBe(0);
});

test('visible diagnostics stay bounded, show hidden traffic and republish while open', async ({ page }) => {
  await page.addInitScript(MIDI_ENVIRONMENT);
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Acceptance Kit · connected');

  // Traffic received while the view is hidden is retained in the bounded
  // non-reactive ring and appears when the view is opened.
  await page.evaluate(async () => {
    const input = (window as unknown as { __rudimentFakeInput: { dispatch(data: number[], timestamp?: number): void } }).__rudimentFakeInput;
    for (let index = 0; index < 15; index += 1) {
      input.dispatch([0x99, 38, 100 + index]);
    }
    await new Promise(resolve => setTimeout(resolve, 150));
  });
  await openDiagnostics(page);
  const rows = page.locator('#onboarding .diagnostics code');
  await expect(rows).toHaveCount(12);
  await expect(rows.first()).toContainText('velocity 114');

  // While visible, further messages keep appearing (bounded rate).
  await page.evaluate(() => {
    (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99, 38, 55]);
  });
  await expect(rows.first()).toContainText('velocity 55');
  await expect(rows).toHaveCount(12);

  // Reopening after closing the disclosure shows the recent traffic again.
  await page.locator('#onboarding').getByText('MIDI diagnostics').click();
  await expect(page.locator('#onboarding .diagnostics code')).toHaveCount(0);
  await page.locator('#onboarding').getByText('MIDI diagnostics').click();
  await expect(page.locator('#onboarding .diagnostics code').first()).toContainText('velocity 55');
});

// Forensic support for the physical-MIDI timestamp audit (issue 41): the
// diagnostics surface must record the wrapper's own stamp next to the
// performance-clock receipt time, flag stamps from a foreign time domain,
// and summarise monotonicity, bursts and the largest receipt delay. The
// fake input travels through the same WebMidi.js wrapper forwarding as a
// physical device, but this cannot verify a physical wrapper or device.
test('diagnostics surface wrapper stamp domain, receipt delay and burst audit', async ({ page }) => {
  await page.addInitScript(MIDI_ENVIRONMENT);
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Acceptance Kit · connected');

  // A burst of three messages in the same tick, one stamp deliberately
  // epoch-like (foreign domain), one note-off and one CC, so the audit covers
  // non-attack messages too.
  await page.evaluate(async () => {
    const input = (window as unknown as { __rudimentFakeInput: { dispatch(data: number[], timestamp?: number): void } }).__rudimentFakeInput;
    input.dispatch([0x99, 38, 100]);
    input.dispatch([0x89, 38, 0]);
    input.dispatch([0xb9, 4, 90], performance.now() + 1_765_000_000_000);
    await new Promise(resolve => setTimeout(resolve, 150));
  });
  await openDiagnostics(page);

  const audit = page.locator('#onboarding .diagnostics .midi-stamp-audit');
  await expect(audit).toContainText('WebMidi.js');
  await expect(audit).toContainText('foreign-domain 1');
  // The positive burst threshold is covered with deterministic receipt times
  // in the Rust unit test. Browser receipt times can exceed the 1 ms window
  // under CI scheduling, so this E2E verifies that the computed count renders.
  await expect(audit).toContainText(/bursts \d+/);
  await expect(audit).toContainText('max Δreceipt');

  const rows = page.locator('#onboarding .diagnostics code');
  await expect(rows).toHaveCount(3);
  // Every row carries the receipt skew beside the wrapper stamp.
  await expect(rows.first()).toContainText('Δreceipt');
  // The epoch-like stamp is flagged as a foreign time domain per message.
  await expect(rows.first()).toContainText('⚠ stamp-domain');
});
