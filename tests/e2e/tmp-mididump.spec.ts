import { test } from './fixtures';

test('tmp mididump', async ({ page }) => {
  test.setTimeout(60_000);
  await page.addInitScript(() => {
    const input: {
      id: string; name: string; manufacturer: string; type: string; state: string; connection: string;
      onmidimessage: ((event: { data: Uint8Array; timeStamp: number }) => void) | null;
      onstatechange: unknown;
      open: () => Promise<unknown>; close: () => Promise<unknown>;
      addEventListener: () => void; removeEventListener: () => void;
      dispatch: (data: number[], timestamp?: number) => void;
    } = {
      id: 'dump-kit', name: 'Dump Kit', manufacturer: 'Rudiment', type: 'input', state: 'connected', connection: 'open', onmidimessage: null, onstatechange: null,
      open: async () => input, close: async () => input, addEventListener: () => {}, removeEventListener: () => {},
      dispatch: (data, timestamp = performance.now()) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
    };
    const access = { inputs: new Map([[input.id, input]]), outputs: new Map(), sysexEnabled: false, onstatechange: null, addEventListener: () => {}, removeEventListener: () => {} };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', { configurable: true, value: { query: async () => ({ state: 'granted', onchange: null }) } });
    Object.assign(window, { __dumpInput: input, __dumpLog: [] as string[] });
    const originalDispatch = input.dispatch.bind(input);
    input.dispatch = (data: number[], timestamp?: number) => {
      (window as unknown as { __dumpLog: string[] }).__dumpLog.push(`dispatch ${JSON.stringify(data)} @${timestamp?.toFixed(0)}`);
      originalDispatch(data, timestamp);
    };
  });
  await page.goto('/');
  await page.waitForFunction(
    () => typeof (window as unknown as { __dumpInput: { onmidimessage: unknown } }).__dumpInput.onmidimessage === 'function',
    null,
    { timeout: 15_000 },
  );
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  const originHolder = { start: 0, beat: -1 };
  await page.evaluate(() => {
    const bridge = (window as unknown as { rudiment: { startAudio: (o: unknown, f: (b: number, n: number, s: number) => void, d: () => void, h: () => void) => unknown } }).rudiment;
    const original = bridge.startAudio;
    bridge.startAudio = (options, frame, done, handoff) =>
      original(options, (beat, now, start) => {
        (window as unknown as { __dumpOrigin: number }).__dumpOrigin = start;
        (window as unknown as { __dumpFrameBeat: number }).__dumpFrameBeat = beat;
        frame(beat, now, start);
      }, done, handoff);
  });
  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  for (let i = 0; i < 40; i += 1) {
    await page.evaluate(() => {
      const runtime = window as unknown as {
        rudiment: { audioDiagnostics(): { currentBeat: number; transportBpm: number; activeRun: boolean } };
        __dumpInput: { dispatch: (data: number[], timestamp?: number) => void };
        __dumpOrigin: number; __dumpFrameBeat: number; __dumpLast: number; __dumpLog: string[];
      };
      const d = runtime.rudiment.audioDiagnostics();
      const beat = Math.floor(d.currentBeat);
      const adoptions = (d as unknown as { continuationAdoptions: number }).continuationAdoptions;
      runtime.__dumpLast ??= -1;
      if (d.activeRun && beat >= 0 && beat > runtime.__dumpLast && Number.isFinite(runtime.__dumpOrigin) && adoptions >= 2) {
        runtime.__dumpLast = beat;
        const stamp = runtime.__dumpOrigin + (runtime.__dumpFrameBeat + (beat + 1 - d.currentBeat)) * (60000 / d.transportBpm);
        runtime.__dumpInput.dispatch([0x99, 38, 108], stamp);
      }
    });
    await page.waitForTimeout(250);
  }
  const dump = await page.evaluate(() => {
    const runtime = window as unknown as { __dumpLog: string[]; rudiment: { audioDiagnostics(): Record<string, unknown> } };
    const judgements = Array.from(document.querySelectorAll('.score-note[data-judgement]')).map((n) => n.getAttribute('data-judgement'));
    return { log: runtime.__dumpLog.slice(-10), judgements, origin: (window as unknown as { __dumpOrigin: number }).__dumpOrigin, status: document.querySelector('.adaptive-status')?.textContent ?? null };
  });
  console.log('MIDIDUMP', JSON.stringify(dump, null, 1));
});
