import { openApp, test, expect, expectSingleScrollRegion } from './fixtures';

// Issue 811: Exercise library and Learning Paths share one modal shell. These
// regressions lock the fixed-header geometry, the single scrollable body and
// the Exercise library rename.

async function shellGeometry(page: import('@playwright/test').Page, selector: string) {
  return page.evaluate((dialogSelector: string) => {
    const dialog = document.querySelector<HTMLElement>(dialogSelector);
    if (!dialog) return null;
    const rect = (element: Element | null) => {
      if (!element) return null;
      const box = element.getBoundingClientRect();
      return {
        left: box.left,
        top: box.top,
        right: box.right,
        bottom: box.bottom,
        width: box.width,
        height: box.height,
      };
    };
    return {
      header: rect(dialog.querySelector('.modal-shell-header')),
      title: rect(dialog.querySelector('h2')),
      close: rect(dialog.querySelector('.modal-shell-close')),
      body: rect(dialog.querySelector('.modal-shell-body')),
      primary: rect(dialog.querySelector('.modal-shell-actions > button:nth-last-child(2)')),
      secondary: rect(dialog.querySelector('.modal-shell-actions > button:first-child')),
    };
  }, selector);
}

test('Exercise library and Learning Paths share identical modal shell header geometry', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await openApp(page);

  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await expect(library).toBeVisible();
  await expect(library.getByRole('heading', { name: 'Exercise library' })).toBeVisible();
  await expect(page.getByRole('button', { name: /Exercise library/ })).toHaveAttribute(
    'aria-label',
    /^Exercise library · \d+ exercises$/,
  );
  await expect(page.locator('body')).not.toContainText('MIDI library');
  const libraryGeometry = await shellGeometry(page, '#midi-library-dialog');
  await page.locator('#midi-library-close').click();
  await expect(library).toBeHidden();

  await page.locator('#learning-paths-trigger').click();
  const paths = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(paths).toBeVisible();
  await paths.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(page.locator('#learning-path-step-list')).toBeVisible();
  const pathsGeometry = await shellGeometry(page, '#learning-paths-dialog');

  expect(libraryGeometry).not.toBeNull();
  expect(pathsGeometry).not.toBeNull();
  expect(pathsGeometry!.header).toEqual(libraryGeometry!.header);
  // Title text widths differ; its position, line box and alignment match.
  expect(pathsGeometry!.title!.left).toBe(libraryGeometry!.title!.left);
  expect(pathsGeometry!.title!.top).toBe(libraryGeometry!.title!.top);
  expect(pathsGeometry!.title!.height).toBe(libraryGeometry!.title!.height);
  expect(pathsGeometry!.close).toEqual(libraryGeometry!.close);
  // Exit Pathway occupies the same primary-action slot as Import MIDI.
  expect(pathsGeometry!.primary!.top).toBe(libraryGeometry!.primary!.top);
  expect(pathsGeometry!.primary!.right).toBe(libraryGeometry!.primary!.right);
  expect(pathsGeometry!.primary!.height).toBe(libraryGeometry!.primary!.height);
});

test('scrolling Learning Paths keeps its header fixed and never shows content under the title', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 560 });
  await openApp(page);

  await page.locator('#learning-paths-trigger').click();
  const modal = page.getByRole('dialog', { name: 'Learning paths' });
  await expect(modal).toBeVisible();
  await modal.getByRole('button', { name: 'Continue Foundations → Advanced' }).click();
  await expect(page.locator('#learning-path-step-list')).toBeVisible();
  await expectSingleScrollRegion(page);

  const readHeader = () =>
    page.evaluate(() => {
      const dialog = document.getElementById('learning-paths-dialog')!;
      const body = document.getElementById('learning-paths-body')!;
      const header = dialog.querySelector<HTMLElement>('.modal-shell-header')!;
      const box = (element: Element) => {
        const rect = element.getBoundingClientRect();
        return { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
      };
      const title = dialog.querySelector('h2')!;
      const close = document.querySelector('#learning-paths-close')!;
      const back = dialog.querySelector('.learning-path-back')!;
      const exit = dialog.querySelector('.learning-path-exit')!;
      const headerRect = box(header);
      const aria = [title, close, back, exit].map((element) => {
        const rect = box(element);
        return element.contains(document.elementFromPoint((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2));
      });
      return {
        header: headerRect,
        title: box(title),
        close: box(close),
        back: box(back),
        exit: box(exit),
        bodyTop: box(body).top,
        scrollTop: body.scrollTop,
        controlsHit: aria.every(Boolean),
      };
    });

  const before = await readHeader();
  expect(before.controlsHit).toBe(true);
  await page.locator('#learning-paths-body').evaluate((element) => {
    element.scrollTop = element.scrollHeight;
  });
  await expect
    .poll(() => page.locator('#learning-paths-body').evaluate((element) => element.scrollTop))
    .toBeGreaterThan(0);
  const after = await readHeader();

  expect(after.scrollTop).toBeGreaterThan(0);
  expect(after.header).toEqual(before.header);
  expect(after.title).toEqual(before.title);
  expect(after.close).toEqual(before.close);
  expect(after.back).toEqual(before.back);
  expect(after.exit).toEqual(before.exit);
  expect(after.controlsHit).toBe(true);
  // The body clips at the fixed header: no visible content can occupy the
  // header band below the title or its buttons.
  expect(after.bodyTop).toBeGreaterThanOrEqual(after.header.bottom - 1);
});

test('scrolling the Exercise library scrolls only its shell body under the fixed header', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 500 });
  await openApp(page);

  await page.locator('#midi-library-trigger').click();
  const library = page.getByRole('dialog', { name: 'Exercise library' });
  await expect(library).toBeVisible();
  const before = await shellGeometry(page, '#midi-library-dialog');
  const scroll = await page.locator('#midi-library-body').evaluate((element) => {
    const overflow = getComputedStyle(element);
    element.scrollTop = element.scrollHeight;
    return {
      overflowY: overflow.overflowY,
      scrollTop: element.scrollTop,
      scrollHeight: element.scrollHeight,
      clientHeight: element.clientHeight,
    };
  });
  const after = await shellGeometry(page, '#midi-library-dialog');
  expect(scroll.overflowY).toBe('auto');
  expect(scroll.scrollHeight).toBeGreaterThan(scroll.clientHeight);
  expect(scroll.scrollTop).toBeGreaterThan(0);
  expect(after!.header).toEqual(before!.header);
  expect(after!.title).toEqual(before!.title);
  expect(after!.close).toEqual(before!.close);
  expect(after!.body!.top).toBeGreaterThanOrEqual(after!.header!.bottom - 1);
});
