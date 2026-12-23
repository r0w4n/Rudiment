import { test, expect, openApp } from './fixtures';
import type { Page } from '@playwright/test';

// Issue 504, sync sequence 5/6: one installation-wide identity, background sync
// after practice and on open, quiet retry, and practice that never waits for a
// relay. The transport and identity are mocked so no real relay or passkey is
// involved; storage and the UI are the real application.

type SyncMockOptions = {
  failFirst?: number;
  hang?: boolean;
  retryBaseMs?: number;
};

async function mockSync(page: Page, options: SyncMockOptions = {}) {
  await page.addInitScript(({ failFirst = 0, hang = false, retryBaseMs = 40 }) => {
    const state = {
      published: [] as unknown[],
      attempts: 0,
    };
    Object.assign(window, { __rudimentSyncMock: state });
    Object.assign(window, {
      __rudimentSyncTest: {
        identity: async () => ({ publicKey: 'npub-test', secretKey: '11'.repeat(32) }),
        createTransport: async () => ({
          publish: async (payload: unknown) => {
            state.attempts += 1;
            if (hang) return new Promise<void>(() => {});
            if (state.attempts <= failFirst) {
              throw Object.assign(new Error('relay refused'), { code: 'relay-down' });
            }
            state.published.push(payload);
          },
          receive: async () => null,
        }),
        collect: async () => ({ marker: state.attempts }),
        apply: async () => {},
        retryBaseMs,
      },
    });
  }, options);
}

const mockState = (page: Page) =>
  page.evaluate(() => (window as any).__rudimentSyncMock as { published: unknown[]; attempts: number });

async function openSettings(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#settings-dialog')).toBeVisible();
}

test('enabling sync runs in the background and survives a reload with no further prompt', async ({ page }) => {
  await mockSync(page);
  await openApp(page);
  await openSettings(page);

  await page.getByRole('button', { name: 'Sync my data' }).click();
  await expect(page.locator('#sync-status')).toContainText('Synced');
  await expect(page.getByRole('button', { name: 'Sync now' })).toBeVisible();
  expect((await mockState(page)).published).toHaveLength(1);

  // Reload: the persisted opt-in starts a sync on open, with no control press
  // and no dialog. The mock's in-page counters reset with the page.
  await page.reload();
  await expect(page.locator('#view-toggle')).toBeVisible();
  await page.waitForFunction(() => (window as any).__rudimentSyncMock?.published.length === 1);
  await expect(page.locator('#profile-dialog')).toHaveCount(0);
  await expect(page.locator('#settings-dialog')).toHaveAttribute('aria-hidden', 'true'); // No prompt opened.
});

test('a refused relay retries quietly and recovers without an error prompt', async ({ page }) => {
  await mockSync(page, { failFirst: 2, retryBaseMs: 150 });
  await openApp(page);
  await openSettings(page);

  await page.getByRole('button', { name: 'Sync my data' }).click();
  await expect(page.locator('#sync-status')).toContainText('retry quietly');
  // waitForFunction does not await an async predicate, so poll the mock's
  // synchronous counters instead of the bridge status promise.
  await page.waitForFunction(() => (window as any).__rudimentSyncMock?.published.length === 1);
  await expect.poll(async () => (await page.evaluate(async () => (await (window as any).rudiment.syncStatus()).phase))).toBe('synced');

  const state = await mockState(page);
  expect(state.attempts).toBe(3);
  expect(state.published).toHaveLength(1);
  await expect(page.locator('.error-row')).toBeHidden();
});

test('a hanging relay never blocks saving a performance or the practice workspace', async ({ page }) => {
  await mockSync(page, { hang: true });
  await openApp(page);
  await openSettings(page);

  await page.getByRole('button', { name: 'Sync my data' }).click();
  await page.waitForFunction(() => (window as any).__rudimentSyncMock?.attempts >= 1);

  const saved = await page.evaluate(async () => {
    const started = performance.now();
    await Promise.race([
      (window as any).rudiment.saveSession({ id: 'while-syncing', bpm: 90, summary: { score: 88 } }),
      new Promise((_, reject) => setTimeout(() => reject(new Error('practice write was blocked')), 2000)),
    ]);
    return performance.now() - started;
  });
  expect(saved).toBeLessThan(2000);

  // The workspace still reacts while the relay request is pending.
  await page.locator('#settings-close').click();
  await page.locator('#visual-metronome').click();
  await expect(page.locator('#metronome-popover')).toBeVisible();
});
