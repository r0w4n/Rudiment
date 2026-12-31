import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

type RowTickable = {
  row: number;
  beats: number;
  kind: 'note' | 'rest';
  writtenDuration?: string;
  beat?: number;
  notationBeat?: number;
  accent?: boolean;
  grace?: boolean;
  midiNotes?: string;
};

async function loadBuiltin(page: Page, title: string) {
  await page.goto('/');
  await page.getByRole('button', { name: /Exercise library/ }).click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await library.getByLabel('Search exercises').fill(title);
  const card = library.locator('.bundled-entry').filter({
    has: page.locator('strong').filter({ hasText: new RegExp(`^${title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`) }),
  });
  await card.locator('.library-load').click();
  await expect(library).toBeHidden();
  await expect(page.locator('.exercise-heading strong')).toHaveText(title);
  await expect(page.locator('#notation svg .score-note').first()).toBeVisible();
}

async function tickables(page: Page): Promise<RowTickable[]> {
  return page.evaluate(() => {
    const svg = document.querySelector('#notation svg')!;
    const staves = [...svg.querySelectorAll('g.vf-stave')]
      .map((stave) => ({ top: (stave as SVGGraphicsElement).getBBox().y }))
      .sort((a, b) => a.top - b.top);
    const rowFor = (y: number) => {
      let best = 0;
      for (let index = 1; index < staves.length; index++)
        if (Math.abs(y - staves[index].top) < Math.abs(y - staves[best].top)) best = index;
      return best;
    };
    const result: RowTickable[] = [];
    for (const group of svg.querySelectorAll('.score-note[data-vex-beats]')) {
      const element = group as HTMLElement;
      const box = (group as unknown as SVGGraphicsElement).getBBox();
      result.push({
        row: Number(element.dataset.systemRow ?? rowFor(box.y + box.height / 2)),
        beats: Number(element.dataset.vexBeats),
        kind: 'note',
        writtenDuration: element.dataset.writtenDuration,
        beat: Number(element.dataset.beat),
        notationBeat: Number(element.dataset.notationBeat),
        accent: element.dataset.accent === 'true',
        grace: element.dataset.grace === 'true',
        midiNotes: element.dataset.midiNotes,
      });
    }
    for (const group of svg.querySelectorAll('[data-score-rest][data-vex-beats]')) {
      const element = group as HTMLElement;
      const box = (group as unknown as SVGGraphicsElement).getBBox();
      result.push({
        row: Number(element.dataset.systemRow ?? rowFor(box.y + box.height / 2)),
        beats: Number(element.dataset.vexBeats),
        kind: 'rest',
      });
    }
    return result;
  });
}

for (const { title, controls } of [
  { title: 'Single Ratamacue', controls: false },
  { title: 'Double Ratamacue', controls: false },
  { title: 'Triple Ratamacue', controls: true },
  { title: 'Single Stroke Four', controls: true },
  { title: 'Swiss Army Triplet', controls: true },
]) {
  test(`${title} bars sum to four VexFlow quarter beats with a clean final release`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await loadBuiltin(page, title);
    const items = await tickables(page);
    const rows = Math.max(...items.map((item) => item.row)) + 1;
    expect(rows).toBe(4);
    for (let row = 0; row < rows; row++) {
      const rowItems = items.filter((item) => item.row === row);
      const total = rowItems.reduce((sum, item) => sum + item.beats, 0);
      expect(total, `${title} bar ${row + 1} VexFlow ticks`).toBeCloseTo(4, 5);
    }
    if (!controls) {
      for (let bar = 0; bar < 4; bar++) {
        const releases = items.filter(
          (item) => item.kind === 'note' && !item.grace && item.notationBeat === bar * 4 + 3 && item.accent,
        );
        expect(releases, `${title} bar ${bar + 1} final accented release`).toHaveLength(1);
        expect(['8', 'q'], `${title} bar ${bar + 1} written release`).toContain(releases[0].writtenDuration);
        expect(releases[0].midiNotes).toBeTruthy();
      }
    }
    const graceNotes = Number(await page.locator('#notation svg').getAttribute('data-grace-note-count'));
    if (title !== 'Single Stroke Four') {
      expect(graceNotes, `${title} grace notes remain attached`).toBeGreaterThan(0);
    }
  });
}
