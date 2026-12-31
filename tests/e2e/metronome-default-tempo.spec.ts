import { test, expect } from './fixtures';
import type { Page } from '@playwright/test';

// Issue #238: the metronome tempo settings must show the selected exercise's
// own default BPM, mark it on the tempo slider at its true position, indicate
// when the current tempo matches it, and offer a one-click return to it. The
// default must follow the loaded exercise (built-in or imported) and never
// follow the current practice tempo.

const TEMPO_MIN = 30;
const TEMPO_MAX = 250;

async function openMetronomePopover(page: Page) {
  await page.locator('#visual-metronome').click();
  await expect(page.getByRole('dialog', { name: 'Metronome' })).toBeVisible();
  const popover = page.locator('#metronome-popover');
  return {
    popover,
    slider: popover.getByLabel('Tempo slider'),
    bpmInput: popover.getByLabel('Tempo in BPM'),
    defaultReset: popover.locator('.tempo-default-reset'),
    defaultTick: popover.locator('.tempo-default-tick'),
  };
}

async function setTempoViaInput(page: Page, bpmInput: import('@playwright/test').Locator, value: string) {
  await bpmInput.fill(value);
  await expect(bpmInput).toHaveValue(value);
}

// Reads the tick's centre relative to the slider and compares it against the
// native thumb's travel. Chrome does not expose a reliable native thumb width
// via getComputedStyle (it echoes the input width), so values outside the
// plausible thumb range fall back to the 18px inset the marker CSS assumes;
// the tolerance absorbs the remaining thumb-metric variance.
async function expectTickAtRatio(
  page: Page,
  slider: import('@playwright/test').Locator,
  defaultBpm: number,
  tolerancePx = 6,
) {
  const ratio = (defaultBpm - TEMPO_MIN) / (TEMPO_MAX - TEMPO_MIN);
  const info = await page.evaluate(
    ([sliderSelector]) => {
      const slider = document.querySelector<HTMLInputElement>(sliderSelector)!;
      const tick = slider.closest('.tempo-slider-wrap')!.querySelector<HTMLElement>('.tempo-default-tick')!;
      const parsed = parseFloat(getComputedStyle(slider, '::-webkit-slider-thumb').width);
      const thumb = parsed && parsed >= 8 && parsed <= 40 ? parsed : 18;
      const sliderBox = slider.getBoundingClientRect();
      const tickBox = tick.getBoundingClientRect();
      return { sliderX: sliderBox.x, sliderWidth: sliderBox.width, thumb, tickX: tickBox.x + tickBox.width / 2 };
    },
    ['#metronome-popover input.tempo-slider'],
  );
  const expected = info.sliderX + info.thumb / 2 + ratio * (info.sliderWidth - info.thumb);
  expect(
    Math.abs(info.tickX - expected),
    `tick centre ${info.tickX} vs expected ${expected} for ${defaultBpm} BPM (${JSON.stringify(info)})`,
  ).toBeLessThanOrEqual(tolerancePx);
}

// Minimal SMF: 4 bars of 4/4 quarter notes (snare, channel 10) at 120 BPM, so
// the exercise's own tempo differs from the built-ins' 60 BPM default.
function fourBarMidiAt120(): Buffer {
  const ppq = 480;
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);
  const varLen = (value: number): number[] => {
    if (value < 128) return [value];
    const bytes = [value & 0x7f];
    let rest = value >> 7;
    while (rest > 0) {
      bytes.unshift((rest & 0x7f) | 0x80);
      rest >>= 7;
    }
    return bytes;
  };
  const track: number[] = [];
  track.push(0x00, 0xff, 0x51, 0x03, 0x07, 0xa1, 0x20); // 120 BPM
  track.push(0x00, 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08); // 4/4
  let position = 0;
  for (let beat = 0; beat < 16; beat += 1) {
    const tick = beat * ppq;
    track.push(...varLen(tick - position), 0x99, 38, 100);
    track.push(...varLen(240), 0x89, 38, 0);
    position = tick + 240;
  }
  track.push(...varLen(240), 0xff, 0x2f, 0x00);
  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}

async function importMidiAt120(page: Page) {
  await page.locator('#midi-library-trigger').click();
  const libraryDialog = page.getByRole('dialog', { name: 'Exercise library' });
  await expect(libraryDialog).toBeVisible();
  const chooser = page.waitForEvent('filechooser');
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooser).setFiles({ name: 'default-120.mid', mimeType: 'audio/midi', buffer: fourBarMidiAt120() });
  await expect(libraryDialog).toHaveCount(0);
}

test('metronome settings show the exercise default separately from the current tempo', async ({ page }) => {
  await page.goto('/');
  const { slider, bpmInput, defaultReset, defaultTick } = await openMetronomePopover(page);
  // The startup exercise defaults to 60 BPM. The label always shows that
  // default, whether or not the current tempo matches it.
  await expect(defaultReset).toHaveText('Default: 60 BPM');
  await expect(defaultTick).toBeVisible();

  await setTempoViaInput(page, bpmInput, '90');
  await expect(slider).toHaveValue('90');
  // Moving the current tempo rewrites the current value only: the default
  // label and marker keep describing the exercise's own tempo.
  await expect(defaultReset).toHaveText('Default: 60 BPM');
  await expect(defaultTick).toBeVisible();
  await expectTickAtRatio(page, slider, 60);
});

test('the default marker stays at the default position while the tempo changes', async ({ page }) => {
  await page.goto('/');
  const { slider, bpmInput, defaultTick } = await openMetronomePopover(page);
  await expectTickAtRatio(page, slider, 60);
  const before = await defaultTick.boundingBox();
  await setTempoViaInput(page, bpmInput, '200');
  await expect(slider).toHaveValue('200');
  const after = await defaultTick.boundingBox();
  expect(before).not.toBeNull();
  expect(after).not.toBeNull();
  expect(Math.abs(after!.x - before!.x), 'tick must not move with the current tempo').toBeLessThan(0.5);
  await expectTickAtRatio(page, slider, 60);
  await setTempoViaInput(page, bpmInput, '60');
  await expect(defaultTick).toBeVisible();
});

test('the default control restores the exact default and neighbours stay selectable', async ({ page }) => {
  await page.goto('/');
  const { slider, bpmInput, defaultReset } = await openMetronomePopover(page);
  await setTempoViaInput(page, bpmInput, '92');
  await expect(defaultReset).toHaveText('Default: 60 BPM');
  await defaultReset.click();
  await expect(slider).toHaveValue('60');
  await expect(bpmInput).toHaveValue('60');
  await expect(defaultReset).toHaveText('Default: 60 BPM');

  // Clicking the label is a full reset, not a snap that traps neighbours:
  // adjacent 1 BPM values must remain reachable from the restored default.
  await slider.focus();
  await page.keyboard.press('ArrowRight');
  await expect(slider).toHaveValue('61');
  await expect(bpmInput).toHaveValue('61');
  await expect(defaultReset).toHaveText('Default: 60 BPM');
});

test('the default tempo control keeps its button appearance in both states', async ({ page }) => {
  await page.goto('/');
  const { slider, bpmInput, defaultReset } = await openMetronomePopover(page);

  const readControl = () =>
    defaultReset.evaluate((element) => {
      const style = getComputedStyle(element);
      return {
        tag: element.tagName,
        borderStyle: style.borderStyle,
        borderWidth: style.borderWidth,
        background: style.backgroundColor,
        decoration: style.textDecorationLine,
        cursor: style.cursor,
        height: element.getBoundingClientRect().height,
      };
    });

  // At the default: still a real button, not a plain label, and subdued
  // because there is nothing to reset.
  await expect(defaultReset).toHaveText('Default: 60 BPM');
  await expect(page.locator('#metronome-popover').getByRole('button', { name: /Default: 60 BPM/ })).toBeVisible();
  await expect(defaultReset).not.toHaveClass(/is-away-from-default/);
  const atDefault = await readControl();

  // Away from the default: same element, same button chrome and height, but
  // emphasised because resetting would change the tempo.
  await setTempoViaInput(page, bpmInput, '90');
  await expect(slider).toHaveValue('90');
  await expect(defaultReset).toHaveText('Default: 60 BPM');
  await expect(page.locator('#metronome-popover').getByRole('button', { name: /Default: 60 BPM/ })).toBeVisible();
  await expect(defaultReset).toHaveClass(/is-away-from-default/);
  const awayFromDefault = await readControl();
  expect(awayFromDefault.background, 'differing tempo must use the emphasised style').not.toBe(atDefault.background);

  for (const control of [atDefault, awayFromDefault]) {
    expect(control.tag).toBe('BUTTON');
    expect(control.borderStyle).toBe('solid');
    expect(control.borderWidth).not.toBe('0px');
    expect(control.background).not.toBe('rgba(0, 0, 0, 0)');
    expect(control.decoration).not.toContain('underline');
    expect(control.cursor).toBe('pointer');
  }
  expect(
    Math.abs(awayFromDefault.height - atDefault.height),
    'button height must not change with the state',
  ).toBeLessThan(0.5);

  // Keyboard activation restores the default, and activating it again while
  // already at the default is harmless.
  await defaultReset.focus();
  await page.keyboard.press('Enter');
  await expect(slider).toHaveValue('60');
  await expect(defaultReset).toHaveText('Default: 60 BPM');
  await expect(defaultReset).not.toHaveClass(/is-away-from-default/);
  const restored = await readControl();
  expect(restored.background, 'resetting must restore the subdued style').toBe(atDefault.background);
  await page.keyboard.press('Enter');
  await expect(slider).toHaveValue('60');
  await expect(bpmInput).toHaveValue('60');
  await expect(defaultReset).toHaveText('Default: 60 BPM');
});

test('switching exercises updates the default marker and label, including imported MIDI', async ({ page }) => {
  test.setTimeout(60_000);
  await page.goto('/');
  await importMidiAt120(page);
  const { slider, bpmInput, defaultReset } = await openMetronomePopover(page);
  // A newly imported piece loads at its own tempo, which the label always
  // shows as the default.
  await expect(defaultReset).toHaveText('Default: 120 BPM');
  await expectTickAtRatio(page, slider, 120);

  await setTempoViaInput(page, bpmInput, '90');
  await expect(defaultReset).toHaveText('Default: 120 BPM');
  await defaultReset.click();
  await expect(slider).toHaveValue('120');
  await expect(bpmInput).toHaveValue('120');
  await expect(defaultReset).toHaveText('Default: 120 BPM');

  // Loading a built-in piece with a different own tempo updates the default
  // again; the tempo is derived from the exercise, never from the practice
  // tempo or a hard-coded value.
  await page.evaluate(() =>
    (
      window as unknown as { rudiment: { loadBundledFromLibrary: (...args: unknown[]) => Promise<void> } }
    ).rudiment.loadBundledFromLibrary('public/exercises/rudiments/pas20_flam.mid', 'Flam'),
  );
  // Loading an exercise closes the metronome pop-up; reopen it and check the
  // freshly derived default.
  let reopened = await openMetronomePopover(page);
  await expect(reopened.defaultReset).toHaveText('Default: 60 BPM');
  await expect(reopened.slider).toHaveValue('60');
  await expectTickAtRatio(page, reopened.slider, 60);
});

test('global settings no longer duplicates metronome controls', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  const drawer = page.locator('#settings-dialog');
  await expect(drawer).toBeVisible();
  // Issue 297: tempo, count-in and the other metronome controls live only in
  // the contextual metronome popover now.
  await expect(drawer.getByLabel('Tempo in BPM')).toHaveCount(0);
  await expect(drawer.getByLabel('Count-in')).toHaveCount(0);
  await expect(drawer.getByLabel('Metronome volume')).toHaveCount(0);
  await expect(page.locator('#metronome-popover').getByLabel('Count-in')).toBeAttached();

  // MIDI drum configuration stays on its contextual surfaces, but latency
  // calibration now belongs only to startup setup (issue 345): the metronome
  // popover must not expose a calibration heading, disclosure or controls.
  await expect(drawer.getByRole('heading', { name: 'MIDI drums' })).toHaveCount(0);
  await expect(drawer.getByRole('heading', { name: 'Latency calibration' })).toHaveCount(0);
  await expect(drawer.getByRole('button', { name: 'Start guided calibration' })).toHaveCount(0);
  await expect(drawer.getByRole('button', { name: 'Open MIDI connection setup' })).toBeVisible();
  const metronome = page.locator('#metronome-popover');
  await expect(metronome.locator('details.metronome-latency')).toHaveCount(0);
  await expect(metronome.getByRole('heading', { name: 'Latency calibration' })).toHaveCount(0);
  await expect(metronome.getByRole('button', { name: 'Start guided calibration' })).toHaveCount(0);
  await expect(metronome.getByLabel('Manual offset')).toHaveCount(0);

  // Diagnostics is a native disclosure, collapsed every time Settings opens,
  // and works from the keyboard with standard expanded/collapsed semantics.
  const diagnostics = drawer.locator('#diagnostics-settings');
  const diagnosticsSummary = diagnostics.locator('summary');
  const performanceCounters = diagnostics.getByLabel('Performance counters');
  await expect(diagnosticsSummary).toHaveText('Diagnostics');
  await expect(diagnostics).not.toHaveAttribute('open', '');
  await expect(performanceCounters).toBeHidden();
  await diagnosticsSummary.focus();
  await page.keyboard.press('Enter');
  await expect(diagnostics).toHaveAttribute('open', '');
  await expect(performanceCounters).toBeVisible();
  await page.keyboard.press('Enter');
  await expect(diagnostics).not.toHaveAttribute('open', '');

  // Reopening global Settings always starts collapsed again.
  await diagnosticsSummary.click();
  await expect(diagnostics).toHaveAttribute('open', '');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#diagnostics-settings')).not.toHaveAttribute('open', '');
});
