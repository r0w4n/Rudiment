import AxeBuilder from '@axe-core/playwright';
import { openApp, test, expect } from './fixtures';
import type { Page } from '@playwright/test';

// The library's combinable filters collapse behind the compact Filters toggle
// (issue 117 feedback); the accessible name is "Filters" or "Filters (n)".
const FILTERS_TOGGLE = /^Filters( \(\d+\))?$/;

const wcagTags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa'];

function contrastRatio(first: string, second: string): number {
  const luminance = (color: string) => {
    const components = color.match(/\d+/g)?.slice(0, 3).map(Number);
    if (!components || components.length !== 3) throw new Error(`Unexpected color: ${color}`);
    return components
      .map((component) => {
        const value = component / 255;
        return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
      })
      .reduce((sum, component, index) => sum + component * [0.2126, 0.7152, 0.0722][index], 0);
  };
  const [lighter, darker] = [luminance(first), luminance(second)].sort((a, b) => b - a);
  return (lighter + 0.05) / (darker + 0.05);
}

async function expectNoWcagViolations(page: Page, context: string, disabledRules: string[] = []) {
  const results = await new AxeBuilder({ page }).withTags(wcagTags).disableRules(disabledRules).analyze();
  expect(
    results.violations.map((violation) => ({
      id: violation.id,
      impact: violation.impact,
      help: violation.help,
      nodes: violation.nodes.map((node) => ({
        target: node.target.join(' '),
        html: node.html,
        failureSummary: node.failureSummary,
      })),
    })),
    `${context} has automated WCAG violations`,
  ).toEqual([]);
}

test('Highway selector and musical feedback are accessible', async ({ page }) => {
  await openApp(page);
  // The display toggle lives in the score header (#100); keyboard operation
  // switches the view and updates its accessible name immediately.
  const viewToggle = page.locator('#view-toggle');
  await expect(viewToggle).toHaveAccessibleName('Switch to Highway');
  await viewToggle.focus();
  await page.keyboard.press('Enter');
  await expect(viewToggle).toHaveAccessibleName('Switch to Notation');
  await expect(page.locator('.highway-note').first()).toHaveAttribute('aria-label', /snare.*expected/);
  await expectNoWcagViolations(page, 'Highway');
});

test('loop control names include the selected visible option', async ({ page }) => {
  await openApp(page);
  const trigger = page.locator('#loop-control-trigger');
  await expect(trigger).toHaveAccessibleName('Loops: 1/1 LOOPS');
  for (const [option, progress] of [
    ['2 LOOPS', '1/2 LOOPS'],
    ['4 LOOPS', '1/4 LOOPS'],
    ['∞ LOOPS', '1/∞ LOOPS'],
    ['1 LOOP', '1/1 LOOPS'],
  ] as const) {
    await trigger.click();
    await page.getByRole('button', { name: option, exact: true }).click();
    await expect(trigger).toHaveAccessibleName(`Loops: ${progress}`);
  }
});

test('controls retain a visible keyboard focus outline in both themes', async ({ page }) => {
  await openApp(page);
  await page.keyboard.press('Tab');
  // Paper controls keep the deep-green outline; controls inside the raised
  // dark settings overlays use the mint accent token (issue 295).
  const expectFocusOutline = async (selector: string, color = 'rgb(36, 108, 91)') => {
    const control = page.locator(selector);
    await control.focus();
    await expect(control).toBeFocused();
    const style = await control.evaluate((element) => {
      const computed = getComputedStyle(element);
      return {
        style: computed.outlineStyle,
        width: Number.parseFloat(computed.outlineWidth),
        color: computed.outlineColor,
      };
    });
    expect(style.style).not.toBe('none');
    expect(style.width).toBeGreaterThanOrEqual(2);
    expect(style.color).toBe(color);
  };
  await expectFocusOutline('.loop-control-trigger', 'rgb(114, 209, 189)');
  await page.locator('#bar-selection-trigger').click();
  await page.keyboard.press('Tab');
  await expectFocusOutline('#bar-selection-popover .bar-selection-close', 'rgb(112, 217, 194)');
  await page.keyboard.press('Escape');
  await page.locator('#visual-metronome').click();
  await page.keyboard.press('Tab');
  await expectFocusOutline('#metronome-popover .bar-selection-close', 'rgb(112, 217, 194)');
  await expectFocusOutline('#metronome-popover input[aria-label="Tempo in BPM"]', 'rgb(112, 217, 194)');
});

test('popover fields use a dark native scheme and contrast-safe colors', async ({ page }) => {
  // Issue 295 replaces the legacy light settings popover with the approved
  // theme-aware raised surface; dark mode renders `color-scheme: dark` fields
  // whose foregrounds and control boundaries still meet WCAG 2.2 AA.
  await openApp(page);
  await page.locator('#visual-metronome').click();
  const popup = page.locator('#metronome-popover');
  const fields = popup.locator('select');
  await expect(fields).toHaveCount(3);
  for (const field of await fields.all()) {
    const style = await field.evaluate((element) => {
      const computed = getComputedStyle(element);
      return {
        scheme: computed.colorScheme,
        foreground: computed.color,
        background: computed.backgroundColor,
        border: computed.borderTopColor,
      };
    });
    expect(style.scheme).toBe('dark');
    expect(contrastRatio(style.foreground, style.background)).toBeGreaterThanOrEqual(4.5);
    expect(contrastRatio(style.border, style.background)).toBeGreaterThanOrEqual(3);
    expect(contrastRatio(style.border, 'rgb(27, 37, 33)')).toBeGreaterThanOrEqual(3);
  }
  const panelColors = await popup.locator('.metronome-count-in').evaluate((element) => ({
    foreground: getComputedStyle(element).color,
    background: getComputedStyle(element.closest('.bar-selection-popover')!).backgroundColor,
  }));
  expect(contrastRatio(panelColors.foreground, panelColors.background)).toBeGreaterThanOrEqual(4.5);
  expect(contrastRatio('rgb(112, 217, 194)', panelColors.background)).toBeGreaterThanOrEqual(3);
  const previewStyle = await popup.getByRole('button', { name: 'Preview' }).evaluate((element) => {
    const style = getComputedStyle(element);
    return {
      font: style.fontFamily,
      foreground: style.color,
      border: style.borderTopColor,
    };
  });
  expect(previewStyle.font).toContain('system-ui');
  // The Preview button is transparent over the raised panel, so its text and
  // outline are validated against the panel colour they actually render on.
  expect(contrastRatio(previewStyle.foreground, panelColors.background)).toBeGreaterThanOrEqual(4.5);
  expect(contrastRatio(previewStyle.border, panelColors.background)).toBeGreaterThanOrEqual(3);
  await page.getByLabel('Select bars').click();
  const barFields = page.locator('#bar-selection-popover input[type="checkbox"]');
  await expect(barFields).toHaveCount(4);
  await expect(barFields.first()).toHaveCSS('color-scheme', 'dark');
  const barColors = await barFields.first().evaluate((element) => ({
    foreground: getComputedStyle(element.closest('label')!).color,
    background: getComputedStyle(element.closest('.bar-selection-popover')!).backgroundColor,
  }));
  expect(contrastRatio(barColors.foreground, barColors.background)).toBeGreaterThanOrEqual(4.5);
});

test('result chart judgement colors contrast with the track', async ({ page }) => {
  await openApp(page);
  const colors = await page.evaluate(() => {
    return ['perfect', 'good', 'early', 'late', 'missed'].map((judgement) => {
      const row = document.createElement('div');
      row.className = `breakdown-row ${judgement}`;
      const track = document.createElement('em');
      const fill = document.createElement('i');
      track.append(fill);
      row.append(track);
      document.body.append(row);
      const result = { fill: getComputedStyle(fill).backgroundColor, track: getComputedStyle(track).backgroundColor };
      row.remove();
      return result;
    });
  });
  for (const { fill, track } of colors) expect(contrastRatio(fill, track)).toBeGreaterThanOrEqual(3);
});

test('settings drawer remains scrollable and closable at narrow and zoomed sizes', async ({ page }) => {
  // 320x180 approximates the CSS viewport at 400% browser zoom on 1280x720.
  // CSS zoom itself does not resize viewport units like browser zoom does.
  for (const { width, height } of [
    { width: 320, height: 568 },
    { width: 844, height: 390 },
    { width: 320, height: 180 },
  ]) {
    await page.setViewportSize({ width, height });
    await openApp(page);
    await page.getByRole('button', { name: 'Open settings' }).click();
    const drawer = page.getByRole('dialog', { name: 'Sound & drums' });
    const reset = drawer.getByRole('button', { name: 'Reset settings & mappings' });
    await reset.scrollIntoViewIfNeeded();
    await expect(reset).toBeInViewport();
    await expect(drawer.getByRole('button', { name: 'Close settings' })).toBeInViewport();
    await page.keyboard.press('Escape');
    await expect(drawer).toBeHidden();
  }
});

test('library controls remain reachable in a very short viewport', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 180 });
  await openApp(page);
  await page.getByRole('button', { name: 'Exercise library' }).click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const header = library.locator('.modal-shell-header');
  const body = library.locator('.modal-shell-body');
  const close = library.getByRole('button', { name: 'Close exercise library' });
  await expect(close).toBeInViewport({ ratio: 1 });
  const headerBefore = await header.boundingBox();
  await expect(body).toHaveCSS('overflow-y', 'auto');
  const card = library.locator('.library-load').first();
  await card.scrollIntoViewIfNeeded();
  await expect(card).toBeInViewport();
  const filters = library.getByRole('button', { name: FILTERS_TOGGLE });
  await filters.scrollIntoViewIfNeeded();
  await expect(filters).toBeInViewport();
  const lastCard = library.locator('.library-load').last();
  await lastCard.scrollIntoViewIfNeeded();
  await expect(lastCard).toBeInViewport();
  expect(await body.evaluate((element) => element.scrollTop)).toBeGreaterThan(0);
  expect(await library.evaluate((element) => element.scrollTop)).toBe(0);
  expect(await header.boundingBox()).toEqual(headerBefore);
  await expect(close).toBeInViewport({ ratio: 1 });
  await close.click();
  await expect(library).toBeHidden();
});

test('practice workspace and score feedback pass automated WCAG checks', async ({ page }) => {
  await openApp(page);
  await page.getByRole('button', { name: /Exercise library/ }).click();
  await page
    .locator('.bundled-entry .library-load')
    .filter({ has: page.locator('strong', { hasText: /^Singles - eighths$/ }) })
    .click();
  await expect(page.locator('.exercise-heading')).toContainText('Singles - eighths');
  await expect(page.locator('.score-note').first()).toBeVisible();
  await expectNoWcagViolations(page, 'Practice workspace');

  await page.evaluate(() => {
    const app = (window as any).rudiment;
    app.updateScore(0, [
      { expected_beat: 0, actual_beat: 0, offset_ms: 0, judgement: 'perfect', score: 100 },
      { expected_beat: 0.5, actual_beat: 0.45, offset_ms: -50, judgement: 'early', score: 70 },
    ]);
  });
  await expect(page.locator('.score-note[data-beat="0"] .vf-notehead')).toHaveAttribute('aria-label', /perfect/);
  await expect(page.locator('.score-note[data-beat="0.5"] .vf-notehead')).toHaveAttribute('aria-label', /early/);
  await expectNoWcagViolations(page, 'Text-equivalent score feedback');
});

test('library, settings, and statistics dialogs pass axe and manage focus', async ({ page }) => {
  await openApp(page);
  await expect(page.locator('.score-note').first()).toBeVisible();

  for (const dialog of [
    { open: 'Exercise library', name: 'Exercise library' },
    { open: 'Open settings', name: 'Sound & drums' },
    { open: 'Stats', name: 'Performance history' },
  ]) {
    const trigger = page.getByRole('button', { name: dialog.open });
    await trigger.click();
    const modal = page.getByRole('dialog', { name: dialog.name });
    await expect(modal).toBeVisible();
    await expect.poll(() => modal.evaluate((element) => element.contains(document.activeElement))).toBe(true);
    await expectNoWcagViolations(page, `${dialog.name} dialog`);
    await page.keyboard.press('Escape');
    await expect(modal).toBeHidden();
    await expect(trigger).toBeFocused();
  }
});

test('library delete confirmation passes axe and restores focus on cancel', async ({ page }) => {
  await openApp(page);
  const libraryTrigger = page.locator('#midi-library-trigger');
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  const chooserPromise = page.waitForEvent('filechooser');
  await libraryTrigger.click();
  await library.getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooserPromise).setFiles('web/public/exercises/quarter-note-reference.mid');
  await expect(library).toBeHidden();

  await libraryTrigger.click();
  const deleteButton = library.getByRole('button', { name: 'Delete quarter-note-reference.mid' });
  await deleteButton.click();

  const confirmation = page.getByRole('alertdialog', { name: 'Delete MIDI file?' });
  await expect(confirmation).toBeVisible();
  await expect(confirmation.getByRole('button', { name: 'Cancel' })).toBeFocused();
  await expectNoWcagViolations(page, 'Library delete confirmation');
  await page.keyboard.press('Escape');
  await expect(confirmation).toBeHidden();
  await expect(deleteButton).toBeFocused();
});

test('contextual metronome and bar controls pass axe and restore focus', async ({ page }) => {
  await openApp(page);
  for (const [triggerSelector, dialogName] of [
    ['#visual-metronome', 'Metronome'],
    ['#bar-selection-trigger', 'Bar selection'],
  ]) {
    const trigger = page.locator(triggerSelector);
    await trigger.focus();
    await page.keyboard.press('Space');
    await expect(trigger).toHaveAttribute('aria-expanded', 'true');
    await expect(page.getByRole('dialog', { name: dialogName })).toBeVisible();
    if (dialogName === 'Metronome') {
      const dialog = page.getByRole('dialog', { name: dialogName });
      await dialog.getByLabel('Tempo slider').focus();
      await page.keyboard.press('ArrowRight');
      await expect(dialog.getByLabel('Tempo in BPM')).toHaveValue('61');
      await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
    }
    await expectNoWcagViolations(page, `${dialogName} popover`);
    await page.keyboard.press('Escape');
    await expect(trigger).toBeFocused();
    await expect(trigger).toHaveAttribute('aria-expanded', 'false');
  }
});

test('keyboard focus remains visible at narrow and zoomed layouts', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await openApp(page);
  await expect(page.locator('.score-note').first()).toBeVisible();
  await expectNoWcagViolations(page, 'Narrow mobile layout');

  await page.setViewportSize({ width: 1280, height: 720 });
  await page.evaluate(() => {
    document.documentElement.style.zoom = '200%';
  });
  await page.keyboard.press('Tab');
  const focused = page.locator(':focus');
  await expect(focused).toBeVisible();
  const focusStyle = await focused.evaluate((element) => {
    const style = getComputedStyle(element);
    return { outlineStyle: style.outlineStyle, outlineWidth: style.outlineWidth };
  });
  expect(focusStyle.outlineStyle).not.toBe('none');
  expect(Number.parseFloat(focusStyle.outlineWidth)).toBeGreaterThanOrEqual(2);
  // CSS zoom is the closest deterministic Playwright approximation to browser
  // zoom. Axe's target-size geometry double-applies that transform, so target
  // size is enforced by the unzoomed desktop and narrow scans above.
  await expectNoWcagViolations(page, 'Desktop 200% zoom layout', ['target-size']);
});

test('coach timing cue meets contrast without moving the notation in both themes and widths', async ({ page }) => {
  await openApp(page);
  // The app defaults to the dark notation theme, so force the supported light
  // theme through its real control before measuring it. Measuring the default
  // and calling it "light" would test dark twice.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('Dark notation').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Issue 760: the cue is a true overlay. Mount the exact cue markup inside the
  // real score surface and prove it never moves the engraved notation, so both
  // themes are measured with their rendered colours and the playhead's
  // coordinate space stays fixed.
  const mountCue = () =>
    page.evaluate(() => {
      const cue = document.createElement('div');
      cue.className = 'coach-cue';
      cue.dataset.cue = 'rushing';
      cue.setAttribute('aria-hidden', 'true');
      const label = document.createElement('span');
      label.className = 'coach-cue-label';
      label.textContent = 'Ease back · Rushing';
      cue.append(label);
      document.querySelector('#score-card')!.append(cue);
    });
  const unmountCue = () => page.evaluate(() => document.querySelector('.coach-cue')?.remove());
  const geometry = () =>
    page.evaluate(() => {
      const notation = document.querySelector('#notation')!.getBoundingClientRect();
      const notes = [...document.querySelectorAll('#notation .score-note')]
        .map((note) => note.getBoundingClientRect())
        .filter((note) => note.width > 0 && note.height > 0)
        .map((note) => ({ top: note.top, left: note.left }));
      return { notationTop: notation.top, notationHeight: notation.height, notes };
    });
  const measure = () =>
    page.evaluate(() => {
      const cue = document.querySelector('.coach-cue') as HTMLElement;
      const label = cue.querySelector('.coach-cue-label') as HTMLElement;
      const card = document.querySelector('#score-card') as HTMLElement;
      return {
        foreground: getComputedStyle(label).color,
        background: getComputedStyle(card).backgroundColor,
        pointerEvents: getComputedStyle(cue).pointerEvents,
        ariaHidden: cue.getAttribute('aria-hidden'),
        glyphs: cue.querySelectorAll('svg').length,
      };
    });

  const assertTheme = async (theme: string) => {
    for (const width of [1280, 375]) {
      await page.setViewportSize({ width, height: 812 });
      await page.evaluate(
        () => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))),
      );
      await unmountCue();
      const before = await geometry();
      await mountCue();
      const measured = await measure();
      const after = await geometry();
      expect(measured.pointerEvents, `${theme} ${width}px pointer events`).toBe('none');
      expect(measured.ariaHidden, `${theme} ${width}px aria hidden`).toBe('true');
      expect(measured.glyphs, `${theme} ${width}px transport glyphs`).toBe(0);
      expect(after.notes.length, `${theme} ${width}px rendered notes`).toBeGreaterThan(0);
      expect(after.notationTop, `${theme} ${width}px notation moved`).toBeCloseTo(before.notationTop, 1);
      expect(after.notationHeight, `${theme} ${width}px notation resized`).toBeCloseTo(before.notationHeight, 1);
      after.notes.forEach((note, index) => {
        expect(note.top, `${theme} ${width}px note ${index} moved vertically`).toBeCloseTo(before.notes[index].top, 1);
        expect(note.left, `${theme} ${width}px note ${index} moved horizontally`).toBeCloseTo(
          before.notes[index].left,
          1,
        );
      });
      expect(
        contrastRatio(measured.foreground, measured.background),
        `${theme} ${width}px cue ${measured.foreground} on ${measured.background}`,
      ).toBeGreaterThanOrEqual(4.5);
    }
    await unmountCue();
  };

  await assertTheme('light');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByLabel('Dark notation').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await assertTheme('dark');
});
