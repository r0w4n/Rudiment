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
