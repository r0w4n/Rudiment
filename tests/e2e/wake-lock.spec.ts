import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

// Regression coverage for issue #244: hands-free practice on iPad Safari was
// interrupted by auto-lock while an exercise was open. The Screen Wake Lock
// policy under test:
// - the lock is acquired while the exercise view is open and held through
//   every session phase (it is bound to the view, not to playback);
// - leaving the exercise view for the library releases it, and re-entering
//   reacquires it;
// - backgrounding releases it and returning to an open exercise reacquires
//   it where the browser permits;
// - a denied or unsupported lock never produces unhandled errors or blocks
//   practice, and denials never start a retry loop.

// navigator.wakeLock is unavailable in the test browser context, so it is
// instrumented before app load: every request/release is counted and the
// live sentinel is exposed so tests can reproduce an OS-initiated release
// without touching production code.
const WAKE_LOCK_STUB = `
  (() => {
    const state = { requests: 0, releases: 0, denials: 0 };
    const config = { deny: false };
    let current = null;
    const makeSentinel = () => {
      const listeners = new Set();
      return {
        released: false,
        addEventListener(type, listener) { if (type === 'release') listeners.add(listener); },
        removeEventListener(type, listener) { if (type === 'release') listeners.delete(listener); },
        release() {
          if (this.released) return Promise.resolve();
          this.released = true;
          state.releases += 1;
          queueMicrotask(() => listeners.forEach(listener => listener(new Event('release'))));
          return Promise.resolve();
        },
        // Reproduces the platform dropping the lock without app action.
        simulateOsRelease() {
          this.released = true;
          state.releases += 1;
          listeners.forEach(listener => listener(new Event('release')));
          current = null;
        },
      };
    };
    const wakeLock = {
      request(type) {
        state.requests += 1;
        state.lastType = type;
        if (config.deny) {
          state.denials += 1;
          return Promise.reject(new DOMException('Wake lock denied', 'NotAllowedError'));
        }
        const sentinel = makeSentinel();
        current = sentinel;
        return Promise.resolve(sentinel);
      },
    };
    Object.defineProperty(navigator, 'wakeLock', { configurable: true, value: wakeLock });
    Object.defineProperty(window, '__rudimentWakeLock', {
      configurable: true,
      value: {
        state,
        get current() { return current; },
        denyNext() { config.deny = true; },
        simulateOsRelease() { current?.simulateOsRelease(); },
      },
    });
  })()
`;

type WakeLockState = { requests: number; releases: number; denials: number; lastType?: string };

const wakeLockState = (page: Page) =>
  page.evaluate(() => (window as unknown as { __rudimentWakeLock: { state: WakeLockState } }).__rudimentWakeLock.state);

const wakeLockHeld = (page: Page) =>
  page.evaluate(() => {
    const wakeLock = (window as unknown as { __rudimentWakeLock: { current: { released: boolean } | null } }).__rudimentWakeLock;
    return Boolean(wakeLock.current && !wakeLock.current.released);
  });

// document.visibilityState is read-only; tests shadow it and deliver the
// event the page reacts to, mirroring the browser transition.
async function simulateVisibility(page: Page, state: 'hidden' | 'visible') {
  await page.evaluate(next => {
    Object.defineProperty(document, 'visibilityState', { value: next, configurable: true });
    document.dispatchEvent(new Event('visibilitychange'));
  }, state);
}

test('acquires the lock while the exercise view is open and reacquires after library exits', async ({ page }) => {
  await page.addInitScript(WAKE_LOCK_STUB);
  const unhandled: string[] = [];
  page.on('pageerror', error => unhandled.push(String(error)));

  await page.goto('/');
  // The exercise view is the first screen: one request, held, no releases.
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, releases: 0 }));
  expect(await wakeLockHeld(page)).toBe(true);

  // Browsing the library leaves the exercise view: release, no reacquire.
  await page.locator('#midi-library-trigger').click();
  await expect(page.locator('#midi-library-close')).toBeVisible();
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, releases: 1 }));
  expect(await wakeLockHeld(page)).toBe(false);

  // Re-entering the workspace reacquires exactly once.
  await page.locator('#midi-library-close').click();
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 2, releases: 1 }));
  expect(await wakeLockHeld(page)).toBe(true);
  expect(unhandled).toEqual([]);
});

test('playback phases hold the lock without extra requests or releases', async ({ page }) => {
  await page.addInitScript(WAKE_LOCK_STUB);
  await page.goto('/');
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, releases: 0 }));

  // Starting a run (count-in, playback) and pausing must not touch the lock:
  // it is bound to the open exercise view, not to the transport phase.
  await page.getByRole('button', { name: /Start (practice|performance)/ }).click();
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, releases: 0 }));
  expect(await wakeLockHeld(page)).toBe(true);
});

test('backgrounding releases the lock and returning to the open exercise reacquires it', async ({ page }) => {
  await page.addInitScript(WAKE_LOCK_STUB);
  await page.goto('/');
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1 }));

  await simulateVisibility(page, 'hidden');
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, releases: 1 }));
  expect(await wakeLockHeld(page)).toBe(false);

  await simulateVisibility(page, 'visible');
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 2, releases: 1 }));
  expect(await wakeLockHeld(page)).toBe(true);

  // A platform-initiated release while visible is not retried: no request
  // loop, and the next explicit transition may re-arm.
  await page.evaluate(() => (window as unknown as { __rudimentWakeLock: { simulateOsRelease(): void } }).__rudimentWakeLock.simulateOsRelease());
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 2, releases: 2 }));
  expect(await wakeLockHeld(page)).toBe(false);
  await simulateVisibility(page, 'hidden');
  await simulateVisibility(page, 'visible');
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 3 }));
  expect(await wakeLockHeld(page)).toBe(true);
});

test('first-run onboarding keeps the lock off until the practice workspace opens', async ({ page }) => {
  await page.addInitScript(WAKE_LOCK_STUB);
  // Runs after the shared fixture's opt-out seed, restoring a fresh profile.
  await page.addInitScript(() => localStorage.removeItem('rudiment-onboarding-skipped'));

  await page.goto('/');
  await expect(page.locator('#onboarding-enter')).toBeVisible();
  expect(await wakeLockState(page)).toEqual({ requests: 0, releases: 0, denials: 0 });

  await page.locator('#onboarding-enter').click();
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, releases: 0 }));
  expect(await wakeLockHeld(page)).toBe(true);
});

test('a denied lock produces no unhandled errors and never retries on its own', async ({ page }) => {
  await page.addInitScript(WAKE_LOCK_STUB);
  await page.addInitScript(() => (window as unknown as { __rudimentWakeLock: { denyNext(): void } }).__rudimentWakeLock.denyNext());
  const unhandled: string[] = [];
  page.on('pageerror', error => unhandled.push(String(error)));

  await page.goto('/');
  // The request is attempted once per activation and the denial is absorbed;
  // the workspace still opens and stays usable.
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 1, denials: 1 }));
  expect(await wakeLockHeld(page)).toBe(false);
  await expect(page.getByRole('button', { name: /Start (practice|performance)/ })).toBeVisible();

  // Visibility churn re-arms but never loops: one request per transition.
  await simulateVisibility(page, 'hidden');
  await simulateVisibility(page, 'visible');
  await expect.poll(() => wakeLockState(page)).toEqual(expect.objectContaining({ requests: 2, denials: 2, releases: 0 }));
  await page.waitForTimeout(250);
  expect(await wakeLockState(page)).toEqual(expect.objectContaining({ requests: 2, denials: 2, releases: 0 }));
  expect(unhandled).toEqual([]);
});

test('an unsupported browser never touches the API or disturbs practice', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'wakeLock', { configurable: true, value: undefined });
  });
  const unhandled: string[] = [];
  page.on('pageerror', error => unhandled.push(String(error)));

  await page.goto('/');
  await expect(page.getByRole('button', { name: /Start (practice|performance)/ })).toBeVisible();
  const exported = await page.evaluate(() => typeof (window as unknown as { rudiment: Record<string, unknown> }).rudiment.setWakeLockActive);
  expect(exported).toBe('function');
  expect(unhandled).toEqual([]);
});
