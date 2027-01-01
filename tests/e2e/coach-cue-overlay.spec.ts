import { expect, setCountIn, test } from './fixtures';
import { setTempo } from './rudiment-helpers';

// Issue 760/847: the timing cue is a true overlay. It must never reserve space
// or move the engraved notation, and the composited playhead overlay must stay
// on the rendered bar with the cue setting on or off. This checks rendered
// rectangles rather than the data-row/data-bar attributes.
test('timing cue overlays the notation without moving it and the playhead stays aligned', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await setTempo(page, '240');
  await page.locator('#visual-metronome').click();
  await setCountIn(page, '0');
  await page.getByLabel('Close metronome settings').click();
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));

  const layout = () =>
    page.evaluate(() => {
      const notation = document.querySelector('#notation')!.getBoundingClientRect();
      const svg = document.querySelector('#notation svg')!.getBoundingClientRect();
      const note = document.querySelector('#notation .score-note')!.getBoundingClientRect();
      return { notationTop: notation.top, svgTop: svg.top, noteTop: note.top, noteLeft: note.left };
    });
  const beforeCue = await layout();
  const expectSameLayout = (
    expected: Awaited<ReturnType<typeof layout>>,
    after: Awaited<ReturnType<typeof layout>>,
    label: string,
  ) => {
    expect(after.notationTop, `${label}: notation top`).toBeCloseTo(expected.notationTop, 1);
    expect(after.svgTop, `${label}: score top`).toBeCloseTo(expected.svgTop, 1);
    expect(after.noteTop, `${label}: first note top`).toBeCloseTo(expected.noteTop, 1);
    expect(after.noteLeft, `${label}: first note left`).toBeCloseTo(expected.noteLeft, 1);
  };
  const alignment = () =>
    page.evaluate(() => {
      const overlay = document.querySelector('.playhead-overlay') as HTMLElement | null;
      const svg = document.querySelector('#notation svg') as SVGSVGElement | null;
      const mirror = document.querySelector('#playhead');
      if (!overlay || !svg || !mirror) return null;
      const row = Number(mirror.getAttribute('data-row'));
      const bounds = JSON.parse(svg.dataset.staffBounds ?? '[]') as Array<{ top: number; bottom: number }>;
      const staff = bounds[row];
      if (!staff) return null;
      const overlayRect = overlay.getBoundingClientRect();
      const svgRect = svg.getBoundingClientRect();
      const expectedTop = svgRect.top + staff.top - 12;
      const expectedHeight = staff.bottom + 12 - (staff.top - 12);
      return {
        visible: overlay.classList.contains('visible'),
        row,
        topError: overlayRect.top - expectedTop,
        heightError: overlayRect.height - expectedHeight,
      };
    });
  const expectAligned = async (label: string, minimumRow = 0) => {
    await expect.poll(async () => (await alignment())?.visible, { timeout: 15_000 }).toBe(true);
    await expect
      .poll(async () => (await alignment())?.row ?? -1, { timeout: 15_000 })
      .toBeGreaterThanOrEqual(minimumRow);
    const state = await alignment();
    expect(state, label).not.toBeNull();
    expect(Math.abs(state!.topError), `${label}: playhead top`).toBeLessThan(1);
    expect(Math.abs(state!.heightError), `${label}: playhead height`).toBeLessThan(1);
  };

  // The cue is on by default independent of Coach observation.
  await expect(page.locator('.coach-cue')).toHaveCount(1);
  expectSameLayout(beforeCue, await layout(), 'cue on while idle');

  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await expectAligned('cue on after Start');
  await expectAligned('cue on on a later system', 1);

  await page.getByRole('button', { name: /Pause/ }).click();
  await page.getByRole('button', { name: /Resume/ }).click();
  await expectAligned('cue on after Resume');

  // Turning the setting off removes the overlay without moving the notation;
  // the playhead stays aligned when practice starts again.
  await page.getByRole('button', { name: /Pause/ }).click();
  const pausedBeforeOff = await layout();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('Timing cue').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('.coach-cue')).toHaveCount(0);
  expectSameLayout(pausedBeforeOff, await layout(), 'cue off');
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await expectAligned('cue off after toggle');

  // Turning the setting back on restores the overlay and layout.
  await page.getByRole('button', { name: /Pause/ }).click();
  const pausedBeforeOn = await layout();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('Timing cue').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('.coach-cue')).toHaveCount(1);
  expectSameLayout(pausedBeforeOn, await layout(), 'cue on again');
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible({ timeout: 15_000 });
  await expectAligned('cue on after restarting');
});
