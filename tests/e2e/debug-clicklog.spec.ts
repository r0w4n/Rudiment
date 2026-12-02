import { test } from './fixtures';

test('debug click log', async ({ page }) => {
  test.setTimeout(120_000);
  page.on('console', (msg) => console.log('PAGE:', msg.text()));
  page.on('pageerror', (err) => console.log('PAGEERROR:', err.message));
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Count-in').selectOption('0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: 'Start adaptive training' }).click();
  await page.waitForTimeout(45_000);
  const dump = await page.evaluate(() => {
    const rudiment = (window as any).rudiment;
    const d = rudiment.audioDiagnostics();
    const clicks = d.metronomeClickSchedule;
    const downbeats = clicks.filter((e: any) => Number.isInteger(e.beat) && e.beat % 4 === 0);
    const gaps = downbeats.slice(1).map((e: any, i: number) => ({
      from: downbeats[i].beat,
      to: e.beat,
      ms: e.performanceTime - downbeats[i].performanceTime,
    }));
    return {
      adoptions: d.continuationAdoptions,
      clicks,
      transportTicks: d.transportTicks,
      currentBeat: d.currentBeat,
      state: d.state,
    };
  });
  console.log('DUMP', JSON.stringify(dump, null, 1));
});
