// Shared drivers for the feature-area specs split out of rudiment.spec.ts
// (issue 461). They used to be private helpers at the top of that one file.
import { expect, type Page } from '@playwright/test';

export async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// The combined loop progress/count control opens its own popover; pick a
// configured loop count from it (`'0'` selects the infinite option).
export async function selectLoops(page: Page, count: '1' | '2' | '3' | '4' | '5' | '6' | '0') {
  await page.locator('#loop-control-trigger').click();
  const name = count === '0' ? '∞ LOOPS' : count === '1' ? '1 LOOP' : `${count} LOOPS`;
  await page.getByRole('button', { name, exact: true }).click();
}

// Repeat-until-Good specs let bar 1 fail, then play its retry (Single
// Paradiddle at 240 BPM: eight eighth notes, 125 ms apart) with keyboard
// strikes. Keyboard scoring uses the event's own timeStamp (issue #769), so
// simulate the strikes at the intended performance times on the audible beat
// clock instead of letting the main thread's timer jitter become the strike
// time. A loaded CI runner can fire a timer >60 ms late (outside the Good
// window) or >100 ms late (an unmatched hit), failing the retry even though
// the strikes were scheduled on the grid. Catch up overdue strikes in the
// same task so a transport frame cannot settle the note between them.
export async function installRepeatBarRetryHits(page: Page) {
  await page.evaluate(() => {
    let started = false;
    const label = document.querySelector('#bar-selection-current')!;
    new MutationObserver(() => {
      if (started || !label.textContent?.includes('TRY 2')) return;
      started = true;
      void (async () => {
        // The attempt label can update during Tone's scheduling look-ahead.
        // Strike on the actual audio-output timeline, not on that UI change.
        let beat = (window as any).rudiment.currentAudioBeat();
        while (!Number.isFinite(beat) || beat < 0.04) {
          await new Promise<void>((resolve) => setTimeout(() => resolve(), 0));
          beat = (window as any).rudiment.currentAudioBeat();
        }
        const beatMs = 60_000 / 240;
        const firstHit = performance.now() - Math.max(0, beat - 0.04) * beatMs;
        for (let index = 0; index < 8; index += 1) {
          const target = firstHit + index * 125;
          const delay = target - performance.now();
          if (delay > 0) {
            await new Promise<void>((resolve) => setTimeout(() => resolve(), delay));
          }
          const event = new KeyboardEvent('keydown', { key: 'j', bubbles: true });
          Object.defineProperty(event, 'timeStamp', {
            value: Math.min(target, performance.now()),
          });
          window.dispatchEvent(event);
        }
      })();
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });
}

const topNavSelectors = ['#midi-library-trigger', '#stats-trigger', '#settings-trigger'];

// Guards the iPad top-navigation touch fix: every control must keep a
// 44x44 CSS-pixel target, use `touch-action: manipulation` so WebKit's
// double-tap-to-zoom recognizer cannot swallow rapid taps, and win
// elementFromPoint at its own centre so no invisible layer intercepts it.
export async function expectTopNavTouchReady(page: Page) {
  for (const selector of topNavSelectors) {
    const control = page.locator(selector).first();
    await control.scrollIntoViewIfNeeded();
    const box = await control.boundingBox();
    expect(box?.width, `${selector} touch width`).toBeGreaterThanOrEqual(44);
    expect(box?.height, `${selector} touch height`).toBeGreaterThanOrEqual(44);
    const selfHit = await control.evaluate((element) => {
      const bounds = element.getBoundingClientRect();
      const hit = document.elementFromPoint(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2);
      return hit === element || (hit instanceof Node && element.contains(hit));
    });
    expect(selfHit, `${selector} is hit-tested at its own centre`).toBe(true);
    expect(await control.evaluate((element) => getComputedStyle(element).touchAction), `${selector} touch-action`).toBe(
      'manipulation',
    );
  }
}
