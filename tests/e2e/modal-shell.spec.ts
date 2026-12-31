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

type ShellGeometry = NonNullable<Awaited<ReturnType<typeof shellGeometry>>>;

function expectSameHeaderGeometry(library: ShellGeometry, paths: ShellGeometry, context = '') {
  expect(paths.header, context).toEqual(library.header);
  // Title text widths differ; its position, line box and alignment match.
  expect(paths.title!.left, context).toBe(library.title!.left);
  expect(paths.title!.top, context).toBe(library.title!.top);
  expect(paths.title!.height, context).toBe(library.title!.height);
  expect(paths.close, context).toEqual(library.close);
  // Exit Pathway occupies the same primary-action slot as Import MIDI.
  expect(paths.primary!.top, context).toBe(library.primary!.top);
  expect(paths.primary!.right, context).toBe(library.primary!.right);
  expect(paths.primary!.height, context).toBe(library.primary!.height);
}

// Dialogs can differ in overall height (the library has a fixed height),
// so compare header size and internal alignment rather than viewport position.
function expectSameHeaderLayout(library: ShellGeometry, paths: ShellGeometry, context = '') {
  expect(paths.header!.width, context).toBe(library.header!.width);
  expect(paths.header!.height, context).toBe(library.header!.height);
  const relative = (geometry: ShellGeometry, field: 'title' | 'close' | 'primary') => {
    const rect = geometry[field]!;
    const header = geometry.header!;
    return {
      left: rect.left - header.left,
      top: rect.top - header.top,
      right: header.right - rect.right,
      bottom: header.bottom - rect.bottom,
      width: rect.width,
      height: rect.height,
    };
  };
  const title = (geometry: ShellGeometry) => {
    const { left, top, height } = relative(geometry, 'title');
    return { left, top, height };
  };
  const primary = (geometry: ShellGeometry) => {
    const { right, top, height } = relative(geometry, 'primary');
    return { right, top, height };
  };
  expect(title(paths), context).toEqual(title(library));
  expect(relative(paths, 'close'), context).toEqual(relative(library, 'close'));
  expect(primary(paths), context).toEqual(primary(library));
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
  expectSameHeaderGeometry(libraryGeometry!, pathsGeometry!);
});

for (const { width, height, path, content } of [
  { width: 800, height: 812, path: 'Zero to Hero', content: '#learning-path-step-list' },
  { width: 375, height: 812, path: 'Foundations → Advanced', content: '#learning-path-step-list' },
  { width: 320, height: 812, path: 'Foundations → Advanced', content: '#learning-path-step-list' },
  { width: 320, height: 180, path: 'Foundations → Advanced', content: '#learning-path-step-list' },
]) {
  // Each test starts in a fresh context without a saved active pathway.
  const viewport = `${width}×${height}`;
  test(`Exercise library and Learning Paths keep shared header geometry at ${viewport}`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await openApp(page);

    await page.locator('#midi-library-trigger').click();
    const library = page.getByRole('dialog', { name: 'Exercise library' });
    await expect(library).toBeVisible();
    const libraryGeometry = await shellGeometry(page, '#midi-library-dialog');
    await page.locator('#midi-library-close').click();
    await expect(library).toBeHidden();

    await page.locator('#learning-paths-trigger').click();
    const paths = page.getByRole('dialog', { name: 'Learning paths' });
    await expect(paths).toBeVisible();
    await paths.getByRole('button', { name: `Continue ${path}` }).click();
    await expect(paths.locator(content)).toBeVisible();
    const pathsGeometry = await shellGeometry(page, '#learning-paths-dialog');

    expect(libraryGeometry, viewport).not.toBeNull();
    expect(pathsGeometry, viewport).not.toBeNull();
    expectSameHeaderLayout(libraryGeometry!, pathsGeometry!, viewport);
    await page.locator('#learning-paths-close').click();
    await expect(paths).toBeHidden();
  });
}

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
      const footer = dialog.querySelector('.modal-shell-footer')!;
      const footerButton = dialog.querySelector('.modal-shell-footer .learning-path-continue')!;
      const headerRect = box(header);
      const aria = [title, close, back, exit, footerButton].map((element) => {
        const rect = box(element);
        return element.contains(document.elementFromPoint((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2));
      });
      return {
        header: headerRect,
        title: box(title),
        close: box(close),
        back: box(back),
        exit: box(exit),
        footer: box(footer),
        footerButton: box(footerButton),
        bodyTop: box(body).top,
        bodyBottom: box(body).bottom,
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
  // The optional footer stays pinned below the scrolling body.
  expect(before.footer.bottom - before.footer.top).toBeGreaterThan(0);
  expect(after.footer).toEqual(before.footer);
  expect(after.footerButton).toEqual(before.footerButton);
  expect(after.bodyBottom).toBeLessThanOrEqual(after.footer.top + 1);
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
