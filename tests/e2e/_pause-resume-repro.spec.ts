import { test } from './fixtures';
import type { Page } from '@playwright/test';

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

const TARGETS = [2.95, 3.1, 6.95, 7.1, 10.95, 11.1, 14.95, 15.1];
// Env-overridable so a focused run can time-box to the exact/near-boundary
// regions under the command guard; the default stays the full sweep.
const targets = (process.env.RUDIMENT_REPRO_TARGETS || TARGETS.join(','))
  .split(',').map((value: string) => Number(value.trim())).filter((value: number) => Number.isFinite(value));
// A mistyped env value must fail loudly instead of silently running zero
// iterations: a vacuous sweep would look like a clean reproduction result
// when reporting evidence for issue 266 (issue 267 review).
const passesValue=Number(process.env.RUDIMENT_REPRO_PASSES||2);
if(!Number.isFinite(passesValue)||passesValue<1)throw new Error(`RUDIMENT_REPRO_PASSES must be a number >= 1, received "${process.env.RUDIMENT_REPRO_PASSES}"`);
if(targets.length===0)throw new Error(`RUDIMENT_REPRO_TARGETS parsed to an empty sweep list, received "${process.env.RUDIMENT_REPRO_TARGETS}"`);
const passes=Math.floor(passesValue);

test('repro: pause/resume first-click accent mismatch', async ({ page }) => {
  test.setTimeout(400000);
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__=true;
    const originalStart=AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeSourceEvents=[];
    AudioBufferSourceNode.prototype.start=function(...args) {
      if(this.buffer)(window as any).__metronomeSourceEvents.push({buffer:this.buffer,time:args[0]??0});
      return originalStart.apply(this,args);
    };
  });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Throttle only during playback so element-stability checks in setup pass.
  const cdp = await page.context().newCDPSession(page);
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });

  const beat = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat as number);
  const mismatches: string[] = [];
  let started = false;

  for (let pass = 0; pass < passes; pass++) {
    for (const target of targets) {
      console.log(`ITER pass=${pass} target=${target}`);
      if (!started) {
        await page.getByRole('button', { name: /Start practice|Resume/ }).click();
        started = true;
      }
      await page.waitForFunction(() => (window as any).rudiment.audioDiagnostics().activeRun === true);
      // Pause just after the target boundary so the live beat straddles it.
      await page.waitForFunction((t) => (window as any).rudiment.audioDiagnostics().currentBeat >= t, target);
      await page.getByRole('button', { name: /Pause/ }).click();
      await page.waitForFunction(() => !(window as any).rudiment.audioDiagnostics().activeRun);
      const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
      await page.evaluate(() => { (window as any).__metronomeSourceEvents = []; });
      await page.getByRole('button', { name: /Resume/ }).click();
      await page.waitForFunction(() => (window as any).__metronomeSourceEvents.filter((event:any)=>(window as any).rudiment.identifyMetronomeBuffer(event.buffer)).length >= 1);
      const resumed = await page.evaluate(() => ((window as any).__metronomeSourceEvents as Array<{buffer:AudioBuffer}>)
        .map((event) => (window as any).rudiment.identifyMetronomeBuffer(event.buffer)).filter(Boolean));
      const resumedStep = Math.ceil(paused.currentBeat);
      const expected = resumedStep % 4 === 0 ? 'woodblock-accent' : 'woodblock-regular';
      if (resumed[0] !== expected) {
        const record = `MISMATCH pass=${pass} target=${target} pausedBeat=${paused.currentBeat} resumedStep=${resumedStep} expected=${expected} actual=${resumed[0]}`;
        console.log(record);
        mismatches.push(record);
      }
      // Restart for the next iteration: restart_run resets and immediately
      // starts a fresh active run (issue 267 revision: it never stops the
      // run, so waiting for activeRun false would hang the sweep).
      await page.getByRole('button', { name: 'Restart practice' }).click();
      await page.waitForFunction(() => (window as any).rudiment.audioDiagnostics().activeRun === true);
    }
  }
  console.log(`DONE: ${mismatches.length} mismatches in ${passes * targets.length} iterations`);
  if (mismatches.length) throw new Error(`${mismatches.length} mismatch(es)`);
});
