import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

// Issue #812: Flam (PAS20) and Drag (PAS31) must display their principals on
// the same offbeat positions the scorer uses (1&, 2&, 3& in every bar), with
// each grace attached to its principal and the opening rest engraved first.

type Rudiment = {
  updateScore(beat: number, items: unknown[], loopAware?: boolean): void;
  setDiagnostic(name: string, value: boolean): void;
};

type NoteGeometry = {
  beat: number;
  notationBeat: number;
  grace: boolean;
  bar: number;
  row: number;
  x: number;
};

const within = (actual: number, expected: number, tolerance: number, message: string) =>
  expect(Math.abs(actual - expected), message).toBeLessThanOrEqual(tolerance);

async function loadBuiltin(page: Page, title: 'Flam' | 'Drag' | 'Singles - quarters') {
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

async function measure(page: Page, beats: number[]) {
  return page.evaluate((probeBeats) => {
    const rudiment = (window as unknown as { rudiment: Rudiment }).rudiment;
    const svg = document.querySelector('#notation svg')!;
    const staves = [...svg.querySelectorAll('g.vf-stave')]
      .map((stave) => {
        const box = (stave as SVGGraphicsElement).getBBox();
        return { top: box.y };
      })
      .sort((a, b) => a.top - b.top);
    const rowFor = (y: number) => {
      let best = 0;
      for (let index = 1; index < staves.length; index++) {
        if (Math.abs(y - staves[index].top) < Math.abs(y - staves[best].top)) best = index;
      }
      return best;
    };
    const notes: NoteGeometry[] = [];
    for (const group of svg.querySelectorAll('.score-note')) {
      const head = group.querySelector('.vf-notehead > text') as SVGGraphicsElement | null;
      if (!head) continue;
      const box = head.getBBox();
      notes.push({
        beat: Number((group as HTMLElement).dataset.beat),
        notationBeat: Number((group as HTMLElement).dataset.notationBeat),
        grace: (group as HTMLElement).dataset.grace === 'true',
        bar: Number((group as HTMLElement).dataset.scoreBar),
        row: Number((group as HTMLElement).dataset.systemRow ?? rowFor(box.y + box.height / 2)),
        x: box.x + box.width / 2,
      });
    }
    const rests = [...svg.querySelectorAll('[data-score-rest]')].map((group) => {
      const box = (group as SVGGraphicsElement).getBBox();
      return {
        row: Number((group as HTMLElement).dataset.systemRow ?? rowFor(box.y + box.height / 2)),
        x: box.x + box.width / 2,
      };
    });
    const probes: { beat: number; x: number }[] = [];
    rudiment.setDiagnostic('perfCounters', true);
    for (const beat of probeBeats) {
      rudiment.updateScore(beat, [], true);
      probes.push({ beat, x: Number(document.querySelector('#playhead')?.getAttribute('data-x')) });
    }
    return { rows: staves.length, notes, rests, probes };
  }, beats);
}

for (const { title, principals, gracePerPrincipal } of [
  { title: 'Flam' as const, principals: 3, gracePerPrincipal: 1 },
  { title: 'Drag' as const, principals: 3, gracePerPrincipal: 2 },
]) {
  test(`${title} renders principals on the offbeats with attached graces and an opening rest`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await loadBuiltin(page, title);
    const probeBeats = [0, 0.5, 1.5, 2.5, 4, 4.5, 5.5, 6.5, 8, 8.5, 9.5, 10.5, 12, 12.5, 13.5, 14.5];
    const { rows, notes, rests, probes } = await measure(page, probeBeats);
    expect(rows, 'four engraved bars').toBe(4);
    const principalNotes = notes.filter((note) => !note.grace);
    const graceNotes = notes.filter((note) => note.grace);
    expect(principalNotes, 'three principals per bar').toHaveLength(12);
    expect(graceNotes, `${title} grace notes`).toHaveLength(12 * gracePerPrincipal);
    for (let bar = 0; bar < 4; bar++) {
      const barNotes = principalNotes
        .filter((note) => note.bar === bar)
        .sort((a, b) => a.notationBeat - b.notationBeat);
      expect(
        barNotes.map((note) => note.notationBeat),
        `bar ${bar + 1} displayed beats`,
      ).toEqual([bar * 4 + 0.5, bar * 4 + 1.5, bar * 4 + 2.5]);
      expect(
        barNotes.map((note) => note.beat),
        `bar ${bar + 1} scored beats`,
      ).toEqual(barNotes.map((note) => note.notationBeat));
      // Playhead alignment proves the rendered x positions share the displayed
      // notation beats, not the raw data-beat attribute alone.
      for (const note of barNotes) {
        const probe = probes.find((candidate) => candidate.beat === note.notationBeat)!;
        within(probe.x, note.x, 3, `bar ${bar + 1} playhead on beat ${note.notationBeat}`);
      }
      const openingProbe = probes.find((candidate) => candidate.beat === bar * 4)!;
      expect(
        barNotes[0].x - openingProbe.x,
        `bar ${bar + 1} opens with a rest before the and-of-1 principal`,
      ).toBeGreaterThan(4);
      const barRests = rests.filter((rest) => rest.row === bar);
      expect(barRests, `bar ${bar + 1} engraved opening rest`).toHaveLength(1);
      expect(barRests[0].x, `bar ${bar + 1} rest precedes the first principal`).toBeLessThan(barNotes[0].x);
      for (const principal of barNotes) {
        const attached = graceNotes
          .filter((grace) => grace.bar === bar && grace.notationBeat === principal.notationBeat)
          .sort((a, b) => a.x - b.x);
        expect(attached, `bar ${bar + 1} graces attached to principal at ${principal.notationBeat}`).toHaveLength(
          gracePerPrincipal,
        );
        for (const grace of attached) {
          expect(grace.x, `bar ${bar + 1} grace precedes its principal`).toBeLessThan(principal.x);
          expect(Math.abs(grace.beat - principal.beat), `bar ${bar + 1} grace interval is authored`).toBeGreaterThan(
            0.01,
          );
        }
      }
    }
  });
}

test('on-beat control keeps its first principal on beat 1', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 900 });
  await loadBuiltin(page, 'Singles - quarters');
  const { notes, probes } = await measure(page, [0]);
  const principals = notes.filter((note) => !note.grace);
  expect(principals).toHaveLength(16);
  const first = principals.filter((note) => note.bar === 0).sort((a, b) => a.notationBeat - b.notationBeat)[0];
  expect(first.notationBeat).toBe(0);
  expect(first.beat).toBe(0);
  within(probes[0].x, first.x, 3, 'on-beat playhead starts on the first principal');
  expect(principals.every((note) => note.beat === note.notationBeat)).toBe(true);
});
