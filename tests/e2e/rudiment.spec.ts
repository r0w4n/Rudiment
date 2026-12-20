import { expandDiagnostics, expandLibraryFilters, FILTERS_TOGGLE_NAME, test, onboardingTest, expect, setCountIn, openLatencyCalibration} from './fixtures';
import type { Page } from '@playwright/test';
import { readFileSync } from 'node:fs';

async function setTempo(page: Page, value: string) {
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Tempo in BPM').fill(value);
  await page.getByLabel('Close metronome settings').click();
}

// The combined loop progress/count control opens its own popover; pick a
// configured loop count from it (`'0'` selects the infinite option).
async function selectLoops(page: Page, count: '1' | '2' | '3' | '4' | '5' | '6' | '0') {
  await page.locator('#loop-control-trigger').click();
  const name = count === '0' ? '∞ LOOPS' : count === '1' ? '1 LOOP' : `${count} LOOPS`;
  await page.getByRole('button', { name, exact: true }).click();
}

const topNavSelectors = ['#midi-library-trigger', '#stats-trigger', '#settings-trigger'];

// Guards the iPad top-navigation touch fix: every control must keep a
// 44x44 CSS-pixel target, use `touch-action: manipulation` so WebKit's
// double-tap-to-zoom recognizer cannot swallow rapid taps, and win
// elementFromPoint at its own centre so no invisible layer intercepts it.
async function expectTopNavTouchReady(page: Page) {
  for (const selector of topNavSelectors) {
    const control = page.locator(selector).first();
    await control.scrollIntoViewIfNeeded();
    const box = await control.boundingBox();
    expect(box?.width, `${selector} touch width`).toBeGreaterThanOrEqual(44);
    expect(box?.height, `${selector} touch height`).toBeGreaterThanOrEqual(44);
    const selfHit = await control.evaluate(element => {
      const bounds = element.getBoundingClientRect();
      const hit = document.elementFromPoint(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2);
      return hit === element || (hit instanceof Node && element.contains(hit));
    });
    expect(selfHit, `${selector} is hit-tested at its own centre`).toBe(true);
    expect(await control.evaluate(element => getComputedStyle(element).touchAction), `${selector} touch-action`).toBe('manipulation');
  }
}

test('acoustic snare layers preload before the first audio interaction', async ({ page }) => {
  const requested:string[]=[];
  page.on('request',request=>{if(/\/audio\/(?:snare-.*|(?:woodblock|click|cowbell)-(?:accent|regular))\.wav$/.test(new URL(request.url()).pathname))requested.push(request.url());});
  await page.goto('/');
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().sampleLayers)).toBe(4);
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().metronomeSampleCount)).toBe(6);
  expect(new Set(requested).size).toBe(10);
  const diagnostics=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics());
  expect(diagnostics.snareStarts).toBe(0);
  expect(diagnostics.activeRun).toBe(false);
  expect(diagnostics.metronomeSampleNames.sort()).toEqual(['click-accent','click-regular','cowbell-accent','cowbell-regular','woodblock-accent','woodblock-regular']);
});

test('first-use workspace renders real notation and lifecycle controls', async ({ page }) => {
  await page.goto('/');
  await expect(page.getByText('Single Paradiddle').first()).toBeVisible();
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('60');
  await expect(page.locator('.topbar .tempo-control')).toHaveCount(0);
  await expect(page.getByText('Audio unlocks on first tap', { exact: true })).toHaveCount(0);
  await expect(page.getByText('Ready when you are', { exact: true })).toHaveCount(0);
  await expect(page.getByText('DEMO INPUT', { exact: true })).toHaveCount(0);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  const scoreBottom=await page.locator('.score-card').evaluate(element=>element.getBoundingClientRect().bottom);
  const controlsTop=await page.locator('.transport').evaluate(element=>element.getBoundingClientRect().top);
  expect(controlsTop-scoreBottom).toBeLessThanOrEqual(20);
  await expect(page.locator('#notation svg')).toHaveCount(1);
  await expect(page.locator('.score-note')).toHaveCount(32);
  await expect(page.locator('#notation')).toContainText('R');
  await expect(page.locator('#notation')).toContainText('L');
  await expect(page.locator('.topbar .status-pill')).toHaveCount(0);
  await expect(page.getByRole('button',{name:'Import MIDI'})).toHaveCount(0);
  const startButton=page.getByRole('button',{name:/Start practice/});
  await expect(startButton.locator('.start-instruction')).toHaveText('Hit your drum to start');
  await expect(page.getByText('Hit your drum to start',{exact:true})).toHaveCount(1);
  const statsButton=page.getByRole('button',{name:'Stats'});
  await expect(statsButton).toBeVisible();
  await expect(statsButton.locator('svg')).toHaveCount(1);
  await expect(statsButton).toHaveText('');
  const settingsButton=page.getByRole('button',{name:'Open settings'});
  await expect(settingsButton.locator('svg.lucide')).toHaveCount(1);
  await expect(settingsButton).toHaveText('');
  const libraryButton=page.getByRole('button',{name:/MIDI library/});
  await expect(libraryButton.locator('svg.lucide')).toHaveCount(1);
  await expect(libraryButton.locator('.library-count')).toHaveText('70');
  await expect(page.locator('.score-meta #midi-library-trigger')).toHaveCount(1);
  await expect(page.locator('.topbar #midi-library-trigger')).toHaveCount(0);
  const topbarButtons=await page.locator('.stats-trigger').evaluateAll(elements=>elements.map(element=>{
    const bounds=element.getBoundingClientRect(),style=getComputedStyle(element);
    return {width:bounds.width,height:bounds.height,background:style.backgroundColor,border:style.border,borderRadius:style.borderRadius};
  }));
  expect(topbarButtons).toHaveLength(5);
  expect(topbarButtons[1]).toEqual(topbarButtons[0]);
  expect(topbarButtons[2]).toEqual(topbarButtons[0]);
  // The Learning Paths trigger (#166) shares the workspace icon-button
  // tokens with its neighbours.
  expect(topbarButtons[3]).toEqual(topbarButtons[0]);
  expect(topbarButtons[4]).toEqual(topbarButtons[0]);
  await expect(page.getByRole('button',{name:'Play snare hit'})).toHaveCount(0);
  await expect(page.getByRole('button',{name:/Preview Acoustic snare/})).toHaveCount(0);
  await expect(page.getByRole('button',{name:'Connect MIDI drums'})).toHaveCount(0);
  await expect(page.locator('.live-assessment')).toHaveCount(0);
  await expect(page.locator('#visual-metronome')).toBeVisible();
  await expect(page.locator('.visual-metronome-beats i')).toHaveCount(4);
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  // Issue 138: the transport row carries exactly three controls - icon-only
  // Restart, the Adaptive toggle and the contextual primary action. The
  // separate Stop control is gone; transport-controls.spec.ts covers the
  // toggle behaviour and layout.
  await expect(page.getByRole('button', { name: /Stop/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Adaptive training' })).toHaveCount(1);
  const transportButtons=await page.locator('.transport').evaluate(element=>{
    const restart=element.querySelector('.restart-button')!.getBoundingClientRect();
    const start=element.querySelector('.start-button')!.getBoundingClientRect();
    return {restartWidth:restart.width,startWidth:start.width,restartBackground:getComputedStyle(element.querySelector('.restart-button')!).backgroundImage,startBackground:getComputedStyle(element.querySelector('.start-button')!).backgroundImage};
  });
  expect(transportButtons.restartWidth).toBeLessThan(transportButtons.startWidth);
  expect(transportButtons.restartBackground).toContain('rgb(32, 42, 38)');
  expect(transportButtons.startBackground).toContain('rgb(76, 243, 217)');
  await expect(page.locator('.restart-button svg.lucide')).toHaveCount(1);
  await expect(startButton.locator('svg.lucide')).toHaveCount(1);
  const timingKey=page.getByLabel('Timing feedback key');
  await expect(timingKey).toBeVisible();
  await expect(timingKey.locator('span')).toHaveText(['Perfect','Good','Early','Late','Unmatched']);
  const timingKeyColours=await timingKey.locator('i').evaluateAll(elements=>elements.map(element=>getComputedStyle(element).backgroundColor));
  expect(timingKeyColours).toEqual(['rgb(47, 207, 136)','rgb(115, 217, 147)','rgb(239, 138, 62)','rgb(168, 121, 221)','rgb(216, 61, 53)']);
  await page.waitForTimeout(450);
  await page.screenshot({ path: 'artifacts/first-run-practice.png', fullPage: true });

  await startButton.click();
  await expect(page.locator('.start-instruction')).toBeHidden();
  await expect.poll(() => page.evaluate(() => (window as unknown as {rudiment:{audioDiagnostics():{clickGain:number}}}).rudiment.audioDiagnostics().clickGain)).toBeGreaterThan(1);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button',{name:'Stats'}).click();
  await expect(page.getByRole('dialog',{name:'Performance history'})).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
  await page.getByRole('button', { name: /Resume/ }).click();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Start practice/ })).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('first-use timing defaults use the stricter practice profile', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button',{name:'Open settings'}).click();
  await expect(page.getByText('Perfect window · ±20 ms')).toBeVisible();
  await expect(page.getByText('Good window · ±60 ms')).toBeVisible();
  await expect(page.getByText(/Matching closes outside ±100 ms/)).toBeVisible();
  const timingSliders=page.locator('section').filter({hasText:'Timing feedback'}).locator('input[type="range"]');
  await expect(timingSliders.nth(0)).toHaveValue('20');
  await expect(timingSliders.nth(1)).toHaveValue('60');
});

test('restarting while audio loads starts one new run without reviving the replaced one', async ({ page }) => {
  await page.route('**/audio/snare-*.wav', async route => {
    await new Promise(resolve => setTimeout(resolve, 350));
    await route.continue();
  });
  await page.goto('/');
  await page.evaluate(() => {
    const app = (window as any).rudiment;
    const original = app.startAudio;
    (window as any).__audioStarts = 0;
    app.startAudio = (...args: unknown[]) => {
      (window as any).__audioStarts += 1;
      return original(...args);
    };
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun), { timeout: 10_000 }).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportTicks), { timeout: 5_000 }).toBeGreaterThan(0);
  expect(await page.evaluate(() => (window as any).__audioStarts)).toBe(2);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
});

test('Restart clears painted note feedback', async ({ page }) => {
  await page.goto('/');
  // Keep the automation round trip comfortably inside the first note's match
  // window; this test is about clearing feedback, not 60 BPM boundary timing.
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/, { timeout: 6_000 });
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.04);
  await page.keyboard.press('j');
  // The run keeps painting missed notes as the playhead passes them, so an
  // exact painted count here races the transport; assert feedback appeared.
  await expect(page.locator('.score-note[data-judgement]').first()).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
  // Issue 248: Reset preserves the tempo set before it, so this test's
  // configured two-bar count-in keeps taking 2 s at 240 BPM. The playhead
  // appears as soon as that count-in finishes, so the wait below is the
  // count-in arithmetic, not slack masking slow playback.
  await expect(page.locator('#visual-metronome')).toContainText('240 BPM');
  // Restart immediately begins a fresh count-in: old feedback is cleared and
  // the replaced run does not keep painting.
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await expect(page.locator('.live-assessment')).toHaveCount(0);
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/, { timeout: 10_000 });
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('percussion engraving aligns the snare, places sticking below without accent displacement, and gives every bar its own system', async ({ page }) => {
  await page.goto('/');
  const geometry = await page.locator('#notation').evaluate((notation) => {
    const svg = notation.querySelector('svg') as SVGSVGElement;
    const head = notation.querySelector('.score-note .vf-notehead > text') as SVGGraphicsElement;
    const bounds = head.getBBox();
    const matrix = head.getCTM()!;
    const headY = matrix.b * (bounds.x + bounds.width / 2) + matrix.d * (bounds.y + bounds.height / 2) + matrix.f;
    const stickingYPositions = [...notation.querySelectorAll('.score-note .vf-annotation > text')]
      .slice(0, 2)
      .map((sticking) => {
        const graphic = sticking as SVGGraphicsElement;
        const stickingBounds = graphic.getBBox();
        const stickingMatrix = graphic.getCTM()!;
        return stickingMatrix.b * (stickingBounds.x + stickingBounds.width / 2)
          + stickingMatrix.d * (stickingBounds.y + stickingBounds.height / 2) + stickingMatrix.f;
      });
    const staves = JSON.parse(svg.dataset.staffBounds || '[]') as Array<{top:number,bottom:number}>;
    return {
      headY,
      stickingYPositions,
      expectedSnareY: staves[0].top + ((staves[0].bottom - staves[0].top) / 4) * 1.5,
      systems: Number(svg.dataset.systemCount),
      barsPerLine: Number(svg.dataset.barsPerLine),
      systemMarkClearances: JSON.parse(svg.dataset.systemMarkClearances || '[]') as number[],
      rowHeight: Number(svg.dataset.systemRowHeight),
      svgHeight: svg.getBoundingClientRect().height,
      viewportHeight: notation.getBoundingClientRect().height,
    };
  });
  expect(Math.abs(geometry.headY - geometry.expectedSnareY)).toBeLessThan(2.5);
  expect(geometry.stickingYPositions).toHaveLength(2);
  expect(geometry.stickingYPositions[0]).toBeGreaterThan(geometry.headY + 10);
  expect(Math.abs(geometry.stickingYPositions[0] - geometry.stickingYPositions[1])).toBeLessThan(1);
  expect(geometry.systems).toBe(4);
  expect(geometry.barsPerLine).toBe(1);
  expect(geometry.systemMarkClearances).toHaveLength(geometry.systems - 1);
  expect(geometry.systemMarkClearances.every(clearance => clearance >= 23.5)).toBe(true);
  expect(geometry.viewportHeight).toBeGreaterThanOrEqual(geometry.rowHeight * 2);

  await page.setViewportSize({ width: 820, height: 1180 });
  await page.reload();
  const tablet = await page.locator('#notation').evaluate((notation) => ({
    systems: Number((notation.querySelector('svg') as SVGSVGElement).dataset.systemCount),
    barsPerLine: Number((notation.querySelector('svg') as SVGSVGElement).dataset.barsPerLine),
    systemMarkClearances: JSON.parse((notation.querySelector('svg') as SVGSVGElement).dataset.systemMarkClearances || '[]') as number[],
    rowHeight: Number((notation.querySelector('svg') as SVGSVGElement).dataset.systemRowHeight),
    svgHeight: (notation.querySelector('svg') as SVGSVGElement).getBoundingClientRect().height,
    viewportHeight: notation.getBoundingClientRect().height,
  }));
  expect(tablet.systems).toBe(4);
  expect(tablet.barsPerLine).toBe(1);
  expect(tablet.systemMarkClearances.every(clearance => clearance >= 23.5)).toBe(true);
  expect(tablet.viewportHeight).toBeGreaterThanOrEqual(tablet.rowHeight * 2);
});

test('sticking labels use hand colours in dark notation and keep their default in light notation', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.score-note .vf-annotation > text').first()).toBeVisible();
  const fills = await page.locator('#notation').evaluate((notation) => {
    const styleOf = (element: SVGGraphicsElement) => getComputedStyle(element).fill;
    const labelsFor = (hand: string) =>
      [...notation.querySelectorAll('.score-note .vf-annotation > text')]
        .filter((text) => text.textContent === hand) as SVGGraphicsElement[];
    const accentSymbol = notation.querySelector('.score-note[data-accent="true"] .vf-notehead > text.score-accent');
    return {
      accentSymbol: accentSymbol ? styleOf(accentSymbol as SVGGraphicsElement) : null,
      right: labelsFor('R').map(styleOf),
      left: labelsFor('L').map(styleOf),
    };
  });
  expect(fills.accentSymbol).toBeTruthy();
  expect(fills.right.length).toBeGreaterThan(0);
  expect(fills.left.length).toBeGreaterThan(0);
  // Every R label uses the turquoise accent symbol colour, every L label the
  // muted amber, independent of accents.
  for (const fill of fills.right) expect(fill).toBe(fills.accentSymbol);
  const leftFill = fills.left[0];
  for (const fill of fills.left) expect(fill).toBe(leftFill);
  expect(leftFill).not.toBe(fills.accentSymbol);
  expect(leftFill).toBe('rgb(217, 183, 122)');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.locator('#settings-dialog').getByLabel('Dark notation').uncheck();
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);
  const light = await page.locator('#notation').evaluate((notation) => {
    const styleOf = (element: SVGGraphicsElement) => getComputedStyle(element).fill;
    const labelsFor = (hand: string) =>
      [...notation.querySelectorAll('.score-note .vf-annotation > text')]
        .filter((text) => text.textContent === hand) as SVGGraphicsElement[];
    return {
      right: labelsFor('R').map(styleOf),
      left: labelsFor('L').map(styleOf),
    };
  });
  expect(light.right.length).toBeGreaterThan(0);
  expect(light.left.length).toBeGreaterThan(0);
  // Light notation keeps its single default label colour for both hands.
  for (const fill of [...light.right, ...light.left]) expect(fill).toBe(light.right[0]);
  expect(light.right[0]).not.toBe(fills.accentSymbol);
  expect(light.right[0]).not.toBe(leftFill);
});

test('tempo changes pause and retime the transport on explicit resume', async ({ page }) => {
  await page.addInitScript(()=>{
    const originalStart=AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeClickTimes=[];
    AudioBufferSourceNode.prototype.start=function(...args){
      const name=(window as any).rudiment?.identifyMetronomeBuffer(this.buffer);
      if(name)(window as any).__metronomeClickTimes.push({name,time:args[0]??0});
      return originalStart.apply(this,args);
    };
  });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).__metronomeClickTimes.length)).toBeGreaterThanOrEqual(2);
  const clickCount=await page.evaluate(()=>(window as any).__metronomeClickTimes.length);
  const before = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  await setTempo(page, '120');
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(paused.currentBeat).toBeGreaterThanOrEqual(before.currentBeat);
  expect(paused.activeRun).toBe(false);
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().transportBpm)).toBeCloseTo(120, 0);
  await expect.poll(()=>page.evaluate(()=>(window as any).__metronomeClickTimes.length)).toBeGreaterThanOrEqual(clickCount+5);
  const after = await page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  expect(after.currentBeat).toBeGreaterThan(paused.currentBeat);
  const clickTimes=await page.evaluate(()=>(window as any).__metronomeClickTimes.map((click:{time:number})=>click.time));
  for(let index=clickTimes.length-3;index<clickTimes.length;index++){
    expect(clickTimes[index]-clickTimes[index-1]).toBeCloseTo(.5,1);
  }
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('BPM can be replaced directly without partial values being clamped mid-entry',async({page})=>{
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const tempo=page.locator('#metronome-popover').getByLabel('Tempo in BPM');

  await tempo.click();
  await page.keyboard.type('120');
  await expect(tempo).toHaveValue('120');

  await page.locator('#metronome-popover .bar-selection-popover-head strong').click();
  await tempo.click();
  await page.keyboard.type('12');
  await expect(tempo).toHaveValue('12');
  await page.keyboard.type('0');
  await expect(tempo).toHaveValue('120');

  await page.locator('#metronome-popover .bar-selection-popover-head strong').click();
  await tempo.click();
  await page.keyboard.type('999');
  await expect(tempo).toHaveValue('999');
  await page.locator('#metronome-popover .bar-selection-popover-head strong').click();
  await expect(tempo).toHaveValue('250');

  await tempo.click();
  await page.keyboard.type('90');
  await expect(tempo).toHaveValue('90');
  await tempo.press('ArrowUp');
  await expect(tempo).toHaveValue('91');
});

test('visual metronome pulses from the audible transport clock and marks the downbeat', async ({ page }) => {
  await page.addInitScript(() => { (window as any).__RUDIMENT_PERF__ = true; });
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.evaluate(() => {
    const root = document.querySelector('#visual-metronome')!;
    (window as any).__visualPulses = [];
    new MutationObserver(() => {
      if (root.getAttribute('data-scheduled-at')) {
        (window as any).__visualPulses.push({ scheduled: Number(root.getAttribute('data-scheduled-at')), observed: performance.now() });
      }
    }).observe(root, { attributes: true, attributeFilter: ['data-pulse'] });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  const visual = page.locator('#visual-metronome');
  await expect(visual).toHaveClass(/active/);
  await expect.poll(() => page.evaluate(() => (window as any).__visualPulses.length)).toBeGreaterThanOrEqual(2);
  const pulses = await page.evaluate(() => (window as any).__visualPulses as Array<{scheduled:number,observed:number}>);
  expect(Math.abs(pulses[0].observed - pulses[0].scheduled)).toBeLessThan(40);
  expect(Math.abs(pulses[1].observed - pulses[1].scheduled)).toBeLessThan(40);
  await expect(visual).toHaveAttribute('aria-label', /beat [1-4] of 4/);
  await expect(page.locator('.visual-metronome-beats i.current')).toHaveCount(1);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(visual).not.toHaveClass(/active/);
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
});

test('pausing during count-in resumes the remaining count-in', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();

  const currentBeat = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat as number);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await expect.poll(currentBeat).toBeGreaterThan(-7);
  expect(await currentBeat()).toBeLessThan(-1);

  await page.getByRole('button', { name: /Pause/ }).click();
  const pausedBeat = await currentBeat();
  await page.waitForTimeout(200);
  expect(await currentBeat()).toBeCloseTo(pausedBeat, 2);

  await page.getByRole('button', { name: 'Resume' }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  const resumedBeat = await currentBeat();
  expect(resumedBeat).toBeGreaterThanOrEqual(pausedBeat - 0.15);
  expect(resumedBeat).toBeLessThan(pausedBeat + 0.5);
  expect(resumedBeat).toBeLessThan(0);

  await expect.poll(currentBeat).toBeGreaterThan(0);
});

test('sampled metronome uses the accented and regular recordings on the transport grid', async ({ page }) => {
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__=true;
    const originalStart=AudioBufferSourceNode.prototype.start;
    const originalOscillator=AudioContext.prototype.createOscillator;
    (window as any).__metronomeSourceEvents=[];
    (window as any).__oscillatorCreations=0;
    AudioBufferSourceNode.prototype.start=function(...args) {
      if(this.buffer)(window as any).__metronomeSourceEvents.push({buffer:this.buffer,time:args[0]??0});
      return originalStart.apply(this,args);
    };
    AudioContext.prototype.createOscillator=function(...args) {
      (window as any).__oscillatorCreations++;
      return originalOscillator.apply(this,args);
    };
  });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  // Optional runner-contention emulation (issue 266): throttle the page's CPU
  // only for the playback phase, after the settings setup above, mirroring
  // the adaptive-continuity revision. Default QA runs unthrottled.
  const throttleRate = Number(process.env.RUDIMENT_E2E_CPU_THROTTLE_RATE || 0);
  if (throttleRate > 1) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttleRate });
  }
  const oscillatorBaseline=await page.evaluate(()=>(window as any).__oscillatorCreations);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).__metronomeSourceEvents.filter((event:any)=>(window as any).rudiment.identifyMetronomeBuffer(event.buffer)).length)).toBeGreaterThanOrEqual(8);
  // The bridge schedules the first practice-grid step directly on the audio
  // timeline (immune to main-thread dispatch latency on resume), so
  // AudioBufferSourceNode.start() call order no longer equals audio-time
  // order: the direct step is recorded synchronously while Tone's tick walk
  // dispatches other grid steps later. The assertion is about the musical
  // sequence on the audio timeline, so consume the events in audio-time order.
  const clicks=await page.evaluate(()=>((window as any).__metronomeSourceEvents as Array<{buffer:AudioBuffer,time:number}>)
    .map(event=>({name:(window as any).rudiment.identifyMetronomeBuffer(event.buffer),time:event.time}))
    .filter(event=>event.name)
    .sort((left,right)=>left.time-right.time));
  expect(clicks.slice(0,8).map(click=>click.name)).toEqual([
    'woodblock-accent','woodblock-regular','woodblock-regular','woodblock-regular',
    'woodblock-accent','woodblock-regular','woodblock-regular','woodblock-regular'
  ]);
  for(let index=1;index<8;index++)expect(clicks[index].time-clicks[index-1].time).toBeCloseTo(.25,1);
  expect(await page.evaluate(()=>(window as any).__oscillatorCreations)).toBe(oscillatorBaseline);
  const scheduling=await page.evaluate(()=>(window as any).rudiment.performanceDiagnostics().metronome_audio_scheduling_ms as number[]);
  expect(scheduling.length).toBeGreaterThanOrEqual(8);
  const orderedScheduling=[...scheduling].sort((left,right)=>left-right);
  expect(orderedScheduling[Math.floor(orderedScheduling.length/2)]).toBeLessThan(2);
  expect(Math.max(...scheduling)).toBeLessThan(10);
  // The pause must land in an accent-expected window so the first resumed
  // click exercises the accent path (issue 266): the historical failure was
  // exactly "expected woodblock-accent, received woodblock-regular", and the
  // former beat-8 anchor always let the pause land at ceil 9-11, so the
  // accent expectation (resumedStep % 4 === 0) was practically unreachable
  // in the mandatory gate. Anchoring just past beat 11 pins ceil(paused
  // beat) to 12 (12 % 4 === 0 → accent) while still leaving the four
  // scheduled grid steps 12..15 for the resumed run, and it cannot
  // undershoot because the pause only happens after the observed beat has
  // already passed 11.05. The post-resume four-click poll rejects an
  // overshoot past 12: beat 13 or later leaves fewer than four scheduled
  // steps (13..15), so a late pause fails loudly instead of silently
  // skipping the accent case. The anchor cannot pass vacuously because the
  // initial eight-click poll above already proves the grid is audible.
  // The pause is triggered from the page's own animation-frame loop instead
  // of a Playwright round trip (issue 266): under runner contention a
  // cross-process click (even actionability-free dispatchEvent) can land
  // several beats after the observed anchor and overshoot the accent window
  // - observed under CPU throttling, where late pauses at ceil 13 left only
  // three scheduled steps and failed the four-click poll below. Clicking the
  // real Pause button from inside the frame that first observes beat 11.05
  // pins the landing to one frame past the threshold (at most ~0.25 beat
  // even at 4x throttling), so the accent window is a contract rather than a
  // cross-process latency race.
  await page
    .evaluate(
      () =>
        new Promise<boolean>((resolve) => {
          const attemptPause = () => {
            const diagnostics = (window as unknown as { rudiment: { audioDiagnostics(): { activeRun: boolean; currentBeat: number } } }).rudiment.audioDiagnostics();
            if (!diagnostics.activeRun) {
              resolve(false);
              return;
            }
            if (diagnostics.currentBeat < 11.05) {
              requestAnimationFrame(attemptPause);
              return;
            }
            const pauseButton = document.querySelector<HTMLButtonElement>('button[aria-label="Pause"]');
            if (!pauseButton) {
              resolve(false);
              return;
            }
            pauseButton.click();
            resolve(true);
          };
          requestAnimationFrame(attemptPause);
        }),
    )
    .then((anchored) => {
      if (!anchored) throw new Error('The pause could not anchor in the accent window (run ended or Pause button missing)');
    });
  // The paused beat must be the settled position the resume path reuses, not
  // a live transport read that races the pause landing on slow or loaded
  // runners (the click can resolve before the renderer applies the pause, so
  // currentBeat would still advance and ceil() could land a step early).
  // activeRun is cleared last in the bridge's stop(), so observing it false
  // means the pause fully landed and lastBeat is final.
  await expect.poll(()=>page.evaluate(()=>!(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  const paused=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics());
  expect(paused.scheduledVoices).toBe(0);
  await page.evaluate(()=>(window as any).__metronomeSourceEvents=[]);
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).__metronomeSourceEvents.filter((event:any)=>(window as any).rudiment.identifyMetronomeBuffer(event.buffer)).length)).toBeGreaterThanOrEqual(4);
  const resumed=await page.evaluate(()=>((window as any).__metronomeSourceEvents as Array<{buffer:AudioBuffer,time:number}>)
    .map(event=>({name:(window as any).rudiment.identifyMetronomeBuffer(event.buffer),time:event.time}))
    .filter(event=>event.name)
    .sort((left,right)=>left.time-right.time));
  const resumedStep=Math.ceil(paused.currentBeat);
  // The accent window is a contract, not a hope (issue 266): the anchor
  // above cannot undershoot beat 11.05 and the four-click poll below cannot
  // pass once the pause lands past 12, so the pause is pinned to the (11,12]
  // window and the first resumed click must be the accent sample - exactly
  // the sample mismatch reported by the historical run.
  expect(resumedStep%4).toBe(0);
  expect(resumed[0].name).toBe('woodblock-accent');
  // The whole resumed grid keeps the transport accent pattern and spacing
  // (issue 266): the remaining steps continue the 4/4 pattern (accent on
  // every fourth beat, regular in between) at the 0.25 s grid spacing of
  // 240 BPM, ordered by their audio-timeline times because the resumed
  // first step is scheduled directly while Tone's tick walk dispatches the
  // later steps.
  const expectedResumed=[0,1,2,3].map(step=>((resumedStep+step)%4===0)?'woodblock-accent':'woodblock-regular');
  expect(resumed.map(click=>click.name)).toEqual(expectedResumed);
  for(let index=1;index<resumed.length;index++)expect(resumed[index].time-resumed[index-1].time).toBeCloseTo(.25,1);
});

test('pause/resume keeps the accent grid across exact and near beat boundaries', async ({ page }) => {
  // Issue 266 acceptance criteria (issue 267 review): the mandatory test
  // above pins the pause to the single (11,12] window, so the resume
  // arithmetic ceil(settled beat) was only ever exercised at one accent
  // step. These anchors straddle the exact beat-12 boundary (just below it,
  // effectively at it, just past it) and walk the following steps, so both
  // sides of an integer boundary and the regular steps that follow are
  // covered in the mandatory gate. The expected first resumed click is
  // derived from the settled paused beat exactly as the bridge computes the
  // resume anchor, so a divergence between the settled transport position,
  // the exact integer boundary and the scheduler's first resumed source
  // fails here exactly as it did in the historical run - the expected
  // sample is never relaxed to match a defect. Two loops keep at least four
  // scheduled grid steps available after every anchor.
  test.setTimeout(150_000);
  await page.addInitScript(() => {
    (window as any).__RUDIMENT_PERF__=true;
    const originalStart=AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeSourceEvents=[];
    AudioBufferSourceNode.prototype.start=function(...args) {
      if(this.buffer)(window as any).__metronomeSourceEvents.push({buffer:this.buffer,time:args[0]??0});
      return originalStart.apply(this,args);
    };
  });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await selectLoops(page, '2');
  // Optional runner-contention emulation, mirroring the sampled-metronome
  // test above: throttle only during playback, after the settings setup.
  const throttleRate = Number(process.env.RUDIMENT_E2E_CPU_THROTTLE_RATE || 0);
  if (throttleRate > 1) {
    const cdp = await page.context().newCDPSession(page);
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: throttleRate });
  }
  const anchors=[11.95,12.0,12.05,13.05,14.05];
  for(const [index,anchor] of anchors.entries()){
    if(index===0)await page.getByRole('button',{name:/Start practice/}).click();
    await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
    // The pause is triggered from the page's own animation-frame loop
    // instead of a Playwright round trip, mirroring the sampled-metronome
    // test above: a cross-process click can land several beats after the
    // observed anchor under runner contention.
    const landed=await page.evaluate((threshold)=>new Promise<boolean>((resolve)=>{
      const attemptPause=()=>{
        const diagnostics=(window as unknown as {rudiment:{audioDiagnostics():{activeRun:boolean;currentBeat:number}}}).rudiment.audioDiagnostics();
        if(!diagnostics.activeRun){resolve(false);return;}
        if(diagnostics.currentBeat<threshold){requestAnimationFrame(attemptPause);return;}
        const pauseButton=document.querySelector<HTMLButtonElement>('button[aria-label="Pause"]');
        if(!pauseButton){resolve(false);return;}
        pauseButton.click();
        resolve(true);
      };
      requestAnimationFrame(attemptPause);
    }),anchor);
    if(!landed)throw new Error(`The pause could not anchor past beat ${anchor} (run ended or Pause button missing)`);
    // The settled position the resume path reuses: activeRun is cleared
    // last in the bridge's stop(), so observing it false means lastBeat is
    // final (same contract as the sampled-metronome test above).
    await expect.poll(()=>page.evaluate(()=>!(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
    const paused=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics());
    expect(paused.scheduledVoices).toBe(0);
    await page.evaluate(()=>{(window as any).__metronomeSourceEvents=[];});
    await page.getByRole('button',{name:/Resume/}).click();
    await expect.poll(()=>page.evaluate(()=>(window as any).__metronomeSourceEvents.filter((event:any)=>(window as any).rudiment.identifyMetronomeBuffer(event.buffer)).length)).toBeGreaterThanOrEqual(4);
    const resumed=await page.evaluate(()=>((window as any).__metronomeSourceEvents as Array<{buffer:AudioBuffer,time:number}>)
      .map(event=>({name:(window as any).rudiment.identifyMetronomeBuffer(event.buffer),time:event.time}))
      .filter(event=>event.name)
      .sort((left,right)=>left.time-right.time));
    const resumedStep=Math.ceil(paused.currentBeat);
    const expectedResumed=[0,1,2,3].map(step=>((resumedStep+step)%4===0)?'woodblock-accent':'woodblock-regular');
    expect(
      resumed.slice(0,4).map(click=>click.name),
      `anchor ${anchor}: paused beat ${paused.currentBeat} resumed at step ${resumedStep}`,
    ).toEqual(expectedResumed);
    for(let index=1;index<resumed.length;index++)expect(resumed[index].time-resumed[index-1].time).toBeCloseTo(.25,1);
    if(index<anchors.length-1){
      // Restart begins a fresh run immediately (reset_for_restart plus
      // start_for_restart keep the run active from beat 0), so the next
      // anchor does not need another Start click and must not wait for the
      // run to stop.
      await page.getByRole('button',{name:'Restart practice'}).click();
    }
  }
});

test('three-beat count-in and preset changes select the matching VCSL samples', async ({ page }) => {
  await page.addInitScript(() => {
    const originalStart=AudioBufferSourceNode.prototype.start;
    (window as any).__metronomeSourceEvents=[];
    AudioBufferSourceNode.prototype.start=function(...args) {
      if(this.buffer)(window as any).__metronomeSourceEvents.push({buffer:this.buffer,time:args[0]??0});
      return originalStart.apply(this,args);
    };
  });
  await page.goto('/');
  await page.getByRole('button',{name:/Start practice/}).click();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await page.locator('#visual-metronome').click();
  for(const [value,accentName] of [['crisp','click-accent'],['cowbell','cowbell-accent']] as const){
    await page.locator('#metronome-popover').getByLabel('Click timbre').selectOption(value);
    await page.evaluate(async(presetValue)=>{
      await (window as any).rudiment.ensureAudio();
      await (window as any).rudiment.previewClick(presetValue,true);
      await (window as any).rudiment.previewClick(presetValue,false);
    },value);
    const previews=await page.evaluate(()=>((window as any).__metronomeSourceEvents as Array<{buffer:AudioBuffer}>)
      .map(event=>(window as any).rudiment.identifyMetronomeBuffer(event.buffer)).filter(Boolean));
    expect(previews.slice(-2)).toEqual([accentName,accentName.replace('accent','regular')]);
  }
  await page.getByLabel('Close metronome settings').click();
  await page.evaluate(()=>{(window as any).rudiment.stopAudio();(window as any).__metronomeSourceEvents=[];});
  await page.evaluate(async()=>{
    await (window as any).rudiment.startAudio({
      bpm:240,sourceBpm:240,tempoMap:[],countInBars:1,meter:3,totalBeats:9,
      offsetBeat:0,exerciseBeats:9,displayRangeStart:0,displayRangeBeats:9,
      subdivision:1,metronome:true,timbre:'cowbell',referenceNotes:[]
    },()=>{},()=>{});
  });
  await expect.poll(()=>page.evaluate(()=>(window as any).__metronomeSourceEvents.filter((event:any)=>(window as any).rudiment.identifyMetronomeBuffer(event.buffer)).length)).toBeGreaterThanOrEqual(8);
  // Same audio-time ordering as above: the direct first practice-grid step
  // is recorded synchronously, before the count-in steps the Tone tick walk
  // dispatches, even though it sounds later. Sort by audio time so the
  // sequence and spacing assertions describe the audible click grid.
  const clicks=await page.evaluate(()=>((window as any).__metronomeSourceEvents as Array<{buffer:AudioBuffer,time:number}>)
    .map(event=>({name:(window as any).rudiment.identifyMetronomeBuffer(event.buffer),time:event.time}))
    .filter(event=>event.name)
    .sort((left,right)=>left.time-right.time));
  expect(clicks.slice(0,8).map(click=>click.name)).toEqual([
    'cowbell-accent','cowbell-regular','cowbell-regular','cowbell-accent',
    'cowbell-regular','cowbell-regular','cowbell-accent','cowbell-regular'
  ]);
  for(let index=1;index<8;index++)expect(clicks[index].time-clicks[index-1].time).toBeCloseTo(.25,1);
  await page.evaluate(()=>(window as any).rudiment.stopAudio());
  expect((await page.evaluate(()=>(window as any).rudiment.audioDiagnostics())).scheduledVoices).toBe(0);
});

test('a missing selected metronome recording reports an explicit playback error', async ({page})=>{
  await page.route('**/audio/cowbell-accent.wav',route=>route.abort());
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  await page.locator('#metronome-popover').getByLabel('Click timbre').selectOption('cowbell');
  await page.locator('#metronome-popover').getByRole('button', { name: 'Preview' }).click();
  await expect(page.locator('#metronome-popover .metronome-preview-error')).toContainText('Metronome preview failed');
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button',{name:/Start practice/}).click();
  await expect(page.locator('.error-row')).toContainText('Unable to load metronome samples');
  const diagnostics=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics());
  expect(diagnostics.metronomeSampleErrors['cowbell-accent']).toContain('Failed to fetch');
});

test('navigation and configuration controls pause an active practice without resetting it', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(.1);
  await page.keyboard.press('j');
  const feedback=page.locator('.score-note[data-judgement], .unmatched-hit-marker').first();
  await expect(feedback).toBeVisible();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  const paused=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat);
  await expect(feedback).toBeVisible();
  await page.waitForTimeout(200);
  expect(await page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat)).toBe(paused);
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();
  await page.getByRole('button', { name: /MIDI library/ }).click();
  await expect(page.getByRole('button', { name: 'Resume' })).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'MIDI library' })).toBeVisible();
});

test('Enter commits and clamps tempo without starting or resuming playback', async ({page}) => {
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const tempo=page.locator('#metronome-popover').getByLabel('Tempo in BPM');
  await tempo.fill('300');
  await tempo.press('Enter');
  await expect(tempo).toHaveValue('250');
  await expect(page.getByRole('button',{name:/Start performance/})).toBeVisible();
  await page.getByLabel('Close metronome settings').click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await expect(page.getByRole('button',{name:'Pause'})).toBeVisible();
  await page.locator('#visual-metronome').click();
  await expect(page.getByRole('button',{name:'Resume'})).toBeVisible();
  await tempo.fill('125');
  await tempo.press('Enter');
  await expect(tempo).toHaveValue('125');
  await page.getByLabel('Close metronome settings').click();
  await expect(page.getByRole('button',{name:'Resume'})).toBeVisible();
  expect(await page.evaluate(()=>(window as any).rudiment.audioDiagnostics().activeRun)).toBe(false);
});

test('automatic results preference persists without disabling recorded sessions', async ({page}) => {
  await page.goto('/');
  await setTempo(page,'240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  const preference=page.getByLabel('Automatically show session statistics');
  await expect(preference).toBeChecked();
  await preference.uncheck();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await expect.poll(()=>page.evaluate(async()=>(await (window as any).rudiment.loadSettings()).autoShowStatistics)).toBe(false);
  await page.reload();
  await page.getByRole('button',{name:'Open settings'}).click();
  await expect(preference).not.toBeChecked();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await expect.poll(()=>page.evaluate(async()=>(await (window as any).rudiment.loadSessions()).length),{timeout:10000}).toBe(1);
  await expect(page.getByRole('dialog',{name:'Session Complete'})).toBeHidden();
  await page.getByRole('button',{name:'Stats'}).click();
  await expect(page.getByRole('dialog',{name:'Performance history'}).locator('.stats-session')).toHaveCount(1);
});

test('historical sessions open their own saved results and return to history', async ({page}) => {
  await page.goto('/');
  await page.evaluate(async()=>{
    for(const [index,score] of [42,89].entries())await (window as any).rudiment.saveSession({
      id:`history-${index}`,endedAt:`2026-11-10T18:0${index}:00Z`,exerciseId:`exercise-${index}`,exerciseTitle:`Exercise ${index}`,exerciseHash:`hash-${index}`,bpm:80+index,inputMode:'demo',scoringVersion:'v3',toleranceMs:60,latencyMs:0,
      summary:{score,matched:8,expected:10,missed:2,extras:index,wrong_instrument:0,mean_abs_error_ms:20,signed_mean_error_ms:0,timing_consistency_ms:10,scoring_version:'v3',results:[]},
      ...(index===0?{}:{observed:[],schemaVersion:1}),mode:'performance'
    });
    await (window as any).rudiment.saveSession({id:'incomplete-record'});
  });
  await page.reload();
  await page.getByRole('button',{name:'Stats'}).click();
  const history=page.getByRole('dialog',{name:'Performance history'});
  await expect(history.locator('.stats-session')).toHaveCount(2);
  await expect(history.getByRole('status')).toContainText('1 incomplete historical record');
  await expect(page.getByRole('button',{name:'Close statistics'})).toBeFocused();
  for(const [index,score] of [[0,42],[1,89]]){
    const entry=history.getByRole('button',{name:new RegExp(`Exercise ${index}`)});
    if(index===0){await entry.focus();await page.keyboard.press('Space');}else await entry.click();
    const result=page.getByRole('dialog',{name:'Session Complete'});
    await expect(result).toContainText(`Exercise ${index} · ${80+index} BPM`);
    await expect(result.locator('.summary-score strong')).toHaveText(String(score));
    await expect(result).toContainText(`${index} extra`);
    await expect(result.getByRole('button',{name:'Perform again'})).toBeHidden();
    await result.getByRole('button',{name:'Back to history'}).click();
    await expect(history).toBeVisible();
  }
});

test('historical progress includes every earlier session of the same exercise',async({page})=>{
  await page.goto('/');
  await page.evaluate(async()=>{
    for(const [index,score] of [48,62,71,68,85].entries())await (window as any).rudiment.saveSession({
      id:`progress-${index+1}`,endedAt:`2026-11-10T18:0${index}:00Z`,exerciseId:'same-midi',exerciseTitle:'Shared title',exerciseHash:'midi-hash',bpm:80+index*10,inputMode:'demo',scoringVersion:index===1?'v2':'v3',toleranceMs:60,latencyMs:0,
      summary:{score,matched:8,expected:10,missed:2,extras:0,wrong_instrument:0,mean_abs_error_ms:20,signed_mean_error_ms:0,timing_consistency_ms:10,scoring_version:'v3',results:[]},observed:[],schemaVersion:1,mode:'performance'
    });
    await (window as any).rudiment.saveSession({id:'other',endedAt:'2026-11-10T18:02:30Z',exerciseId:'other-midi',exerciseTitle:'Shared title',exerciseHash:'other-hash',bpm:80,inputMode:'demo',scoringVersion:'v3',toleranceMs:60,latencyMs:0,summary:{score:99,matched:1,expected:1,missed:0,extras:0,wrong_instrument:0,mean_abs_error_ms:null,signed_mean_error_ms:null,scoring_version:'v3',results:[]},observed:[],schemaVersion:1});
  });
  await page.reload();
  await page.getByRole('button',{name:'Stats'}).click();
  const history=page.getByRole('dialog',{name:'Performance history'});
  await expect(history.locator('.stats-session')).toHaveCount(6);
  for(const [score,expected] of [[68,[48,62,71,68]],[85,[48,62,71,68,85]]] as Array<[number,number[]]>){
    await history.locator('.stats-session').filter({hasText:`${score}/100`}).click();
    const result=page.getByRole('dialog',{name:'Session Complete'});
    await expect(result.locator('.summary-score strong')).toHaveText(String(score));
    await expect(result.locator('.progress-point')).toHaveCount(expected.length);
    expect(await result.locator('.progress-point').evaluateAll(points=>points.map(point=>Number(point.getAttribute('data-score'))))).toEqual(expected);
    await expect(result.locator('.progress-point.latest')).toHaveAttribute('data-score',String(score));
    await expect(result.locator('.progress-session-tick')).toHaveCount(expected.length);
    await expect(result.locator('.progress-session-label')).toHaveCount(0);
    await result.getByRole('button',{name:'Back to history'}).click();
  }
});

test('top controls remain interactive in browser fullscreen', async ({page}) => {
  await page.goto('/');
  await page.evaluate(()=>{
    document.querySelector('.score-card')!.addEventListener('click',event=>{
      event.preventDefault();
      void document.documentElement.requestFullscreen().catch(error=>{(window as any).__fullscreenError=String(error);});
    },{once:true});
  });
  await page.locator('.score-card').click();
  const fullscreenError=await page.evaluate(()=>(window as any).__fullscreenError);
  test.skip(fullscreenError==='TypeError: not granted',`Fullscreen API was rejected by the browser: ${fullscreenError}`);
  expect(fullscreenError).toBeUndefined();
  await expect.poll(()=>page.evaluate(()=>Boolean(document.fullscreenElement))).toBe(true);
  await page.getByRole('button',{name:/MIDI library/}).click();
  await expect(page.getByRole('dialog',{name:'MIDI library'})).toBeVisible();
  await page.getByRole('button',{name:'Close MIDI library'}).click();
  await page.getByRole('button',{name:'Stats'}).click();
  await expect(page.getByRole('dialog',{name:'Performance history'})).toBeVisible();
  await page.getByRole('button',{name:'Close statistics'}).click();
  await page.getByRole('button',{name:'Open settings'}).click();
  await expect(page.getByRole('dialog',{name:'Sound & drums'})).toBeVisible();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await expectTopNavTouchReady(page);
  await page.evaluate(()=>document.exitFullscreen());
});

test('top navigation controls provide 44px touch targets with unobstructed hit areas', async ({page}) => {
  await page.goto('/');
  await expectTopNavTouchReady(page);
});

// iPadOS WebKit keeps stale tap hit-test geometry for composited layers
// (backdrop-filter / position:fixed) after a viewport resize, which made
// top navigation and dialog close buttons need 5-10 taps in full-screen.
// These layers must never rely on backdrop-filter again.
test('dialog overlays do not use backdrop-filter', async ({page}) => {
  await page.goto('/');
  const results = await page.evaluate(() => ['.drawer-backdrop', '.stats-backdrop', '.result-backdrop', '.delete-confirm-backdrop'].map(selector => {
    const element = document.querySelector(selector);
    return { selector, present: Boolean(element), backdropFilter: element ? getComputedStyle(element).backdropFilter : 'none' };
  }));
  for (const result of results) {
    expect(result.backdropFilter, `${result.selector} backdrop-filter`).toBe('none');
  }
  expect(results.filter(result => result.present).map(result => result.selector)).toEqual(['.drawer-backdrop', '.stats-backdrop', '.result-backdrop']);
});

test.describe('iPad landscape touch navigation', () => {
  test.use({ viewport: { width: 1194, height: 834 }, hasTouch: true });

  test('top navigation controls open and close dialogs with single taps', async ({page}) => {
    await page.goto('/');
    await page.locator('#stats-trigger').tap();
    await expect(page.getByRole('dialog',{name:'Performance history'})).toBeVisible();
    await page.getByRole('button',{name:'Close statistics'}).tap();
    await page.locator('#settings-trigger').tap();
    await expect(page.getByRole('dialog',{name:'Sound & drums'})).toBeVisible();
    await page.getByRole('button',{name:'Close settings'}).first().tap();
    await page.locator('#midi-library-trigger').tap();
    await expect(page.getByRole('dialog',{name:'MIDI library'})).toBeVisible();
    await page.getByRole('button',{name:'Close MIDI library'}).tap();
    await expectTopNavTouchReady(page);
  });

  test('touch targets stay aligned with visible controls in browser fullscreen', async ({page}) => {
    await page.goto('/');
    await page.evaluate(()=>{
      document.querySelector('.score-card')!.addEventListener('click',event=>{
        event.preventDefault();
        void document.documentElement.requestFullscreen().catch(error=>{(window as any).__fullscreenError=String(error);});
      },{once:true});
    });
    await page.locator('.score-card').tap();
    const fullscreenError=await page.evaluate(()=>(window as any).__fullscreenError);
    test.skip(fullscreenError==='TypeError: not granted',`Fullscreen API was rejected by the browser: ${fullscreenError}`);
    expect(fullscreenError).toBeUndefined();
    await expect.poll(()=>page.evaluate(()=>Boolean(document.fullscreenElement))).toBe(true);
    await expectTopNavTouchReady(page);
    await page.evaluate(()=>document.exitFullscreen());
  });
});

test('built-in difficulty filter finds playable beginner, intermediate and advanced exercises', async ({page}) => {
  await page.goto('/');
  await page.getByRole('button',{name:/MIDI library/}).click();
  await expandLibraryFilters(page);
  const library=page.getByRole('dialog',{name:'MIDI library'});
  const difficulty=library.getByLabel('Exercise difficulty');
  await difficulty.selectOption('Beginner');
  // No pagination: every filtered exercise renders in one scrolling list.
  await expect(library.locator('.bundled-entry')).toHaveCount(21);
  await expect(library.locator('.bundled-entry')).toContainText(['Singles - quarters','Single Paradiddle']);
  await difficulty.selectOption('Intermediate');
  await expect(library.locator('.bundled-entry').first()).toContainText('Intermediate');
  await difficulty.selectOption('Advanced');
  await expect(library.locator('.bundled-entry')).toHaveCount(25);
  await expect(library.locator('.bundled-entry').first()).toContainText('Advanced');
  await difficulty.selectOption('Beginner');
  await library.locator('.bundled-entry .library-load').filter({hasText:'Singles - quarters'}).click();
  await expect(page.locator('.exercise-heading strong')).toHaveText('Singles - quarters');
  await expect(page.locator('.score-note')).toHaveCount(16);
  await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count','4');
});

test('library difficulty filter persists across reload', async ({page}) => {
  await page.goto('/');
  await page.getByRole('button',{name:/MIDI library/}).click();
  await expandLibraryFilters(page);
  const library=page.getByRole('dialog',{name:'MIDI library'});
  const difficulty=library.getByLabel('Exercise difficulty');
  await difficulty.selectOption('Beginner');
  await library.getByRole('button',{name:'Close MIDI library'}).click();
  await expect.poll(() => page.evaluate(() => localStorage.getItem('rudiment-library-filters'))).toContain('Beginner');
  await page.reload();
  await page.getByRole('button',{name:/MIDI library/}).click();
  // The reopened library starts collapsed and already filtered.
  await expect(page.getByRole('button',{name:FILTERS_TOGGLE_NAME})).toHaveText('Filters (1)');
  await expect(page.locator('.bundled-entry')).toHaveCount(21);
  await expandLibraryFilters(page);
  await expect(page.getByRole('dialog',{name:'MIDI library'}).getByLabel('Exercise difficulty')).toHaveValue('Beginner');
});

test('bar popover trigger has no persistent pointer outline and keeps keyboard focus', async ({page}) => {
  await page.goto('/');
  const trigger=page.locator('#bar-selection-trigger');
  await trigger.click();
  await expect(page.getByRole('dialog',{name:'Bar selection'})).toBeVisible();
  const pointerStyle=await trigger.evaluate(element=>({outline:getComputedStyle(element).outlineStyle,focusVisible:element.matches(':focus-visible')}));
  expect(pointerStyle).toEqual({outline:'none',focusVisible:false});
  await page.keyboard.press('Escape');
  await page.keyboard.press('Tab');
  await trigger.focus();
  await expect(trigger).toBeFocused();
  expect(await trigger.evaluate(element=>element.matches(':focus-visible')&&getComputedStyle(element).outlineStyle!=='none')).toBe(true);
});

test('loop popover trigger has no persistent pointer outline and keeps keyboard focus',async({page})=>{
  await page.goto('/');
  const trigger=page.locator('#loop-control-trigger');
  await trigger.click();
  await expect(page.getByRole('dialog',{name:'Loop count'})).toBeVisible();
  const pointerStyle=await trigger.evaluate(element=>({outline:getComputedStyle(element).outlineStyle,focusVisible:element.matches(':focus-visible')}));
  expect(pointerStyle).toEqual({outline:'none',focusVisible:false});
  await page.keyboard.press('Escape');
  await expect(page.locator('#loop-selection-popover')).toBeHidden();
  await page.keyboard.press('Tab');
  await trigger.focus();
  await expect(trigger).toBeFocused();
  expect(await trigger.evaluate(element=>element.matches(':focus-visible')&&getComputedStyle(element).outlineStyle!=='none')).toBe(true);
});

// Regression for #79: the loop control sits at the right edge of the score, so
// its popover must anchor to the trigger's right edge and stay inside the
// viewport (with all options clickable) on desktop and narrow screens.
const loopPopoverViewports=[{width:1280,height:900},{width:390,height:844}];

test('loop popover stays inside the viewport at desktop and narrow widths',async({page})=>{
  await page.goto('/');
  await expect(page.locator('#loop-control-trigger')).toBeVisible();
  const popover=page.locator('#loop-selection-popover');
  for(const viewport of loopPopoverViewports){
    await page.setViewportSize(viewport);
    await page.locator('#loop-control-trigger').click();
    await expect(popover).toBeVisible();
    const inside=await popover.evaluate(element=>{
      const rect=element.getBoundingClientRect();
      return rect.left>=0&&rect.right<=window.innerWidth&&rect.top>=0&&rect.bottom<=window.innerHeight;
    });
    expect(inside,`popover rect within viewport at ${viewport.width}x${viewport.height}`).toBe(true);
    for(const option of await popover.locator('.loop-option').all()){
      const optionInside=await option.evaluate(element=>{
        const rect=element.getBoundingClientRect();
        return rect.left>=0&&rect.right<=window.innerWidth&&rect.top>=0&&rect.bottom<=window.innerHeight;
      });
      expect(optionInside,`loop option within viewport at ${viewport.width}x${viewport.height}`).toBe(true);
    }
    await popover.getByRole('button',{name:'2 LOOPS',exact:true}).click();
    await expect(popover).toBeHidden();
    await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  }
  // Resizing or rotating while open must not push the popover off-screen.
  await page.setViewportSize({width:1440,height:900});
  await page.locator('#loop-control-trigger').click();
  await expect(popover).toBeVisible();
  await page.setViewportSize({width:412,height:915});
  const stillInside=await popover.evaluate(element=>{
    const rect=element.getBoundingClientRect();
    return rect.left>=0&&rect.right<=window.innerWidth&&rect.top>=0&&rect.bottom<=window.innerHeight;
  });
  expect(stillInside,'popover rect within viewport after resizing while open').toBe(true);
  await page.keyboard.press('Escape');
  await expect(popover).toBeHidden();
});

test('practice time persists active playback but excludes pauses and settings', async ({page}) => {
  await page.goto('/');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(.1);
  await page.keyboard.press('j');
  await page.waitForTimeout(400);
  await page.getByRole('button',{name:'Open settings'}).click();
  const first=await page.evaluate(()=>(window as any).rudiment.loadPracticeTime());
  expect(first).toBeGreaterThan(400);
  await page.waitForTimeout(600);
  expect(await page.evaluate(()=>(window as any).rudiment.loadPracticeTime())).toBeCloseTo(first,0);
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:'Resume'}).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.waitForTimeout(450);
  await page.getByRole('button',{name:/Restart/}).click();
  const total=await page.evaluate(()=>(window as any).rudiment.loadPracticeTime());
  expect(total-first).toBeGreaterThan(350);
  expect(total-first).toBeLessThan(1100);
  await page.reload();
  expect(await page.evaluate(()=>(window as any).rudiment.loadPracticeTime())).toBeCloseTo(total,0);
  await page.getByRole('button',{name:'Stats'}).click();
  await expect(page.locator('.practice-time-card strong')).toHaveText('0 minutes');
});

onboardingTest('guided keyboard calibration flow: practice exclusion, extras, misses and apply',async({page})=>{
  await page.goto('/');
  await openLatencyCalibration(page);
  // Two practice cues and eight measured cues share an instant; the final
  // two measured beats are far ahead and expire as misses. The strike
  // schedule is anchored to the stashed cue times so pairing is
  // deterministic: two premature strikes (during the count-in) and twelve
  // on-beat strikes.
  await page.evaluate(()=>{
    const invoke=performance.now();
    const cues=[...Array(10).fill(invoke+1000),invoke+5200,invoke+5200];
    (window as any).rudiment.__cues=cues;
    (window as any).rudiment.startCalibration=()=>Promise.resolve(cues);
  });
  await page.getByRole('button',{name:'Start guided calibration'}).click();
  await expect(page.locator('.cal-status .cal-label')).toContainText(/Preparing|Calibrating|Practice|Get ready/);
  await page.evaluate(()=>{
    const cues=(window as any).rudiment.__cues;
    const strike=(at:number)=>setTimeout(()=>window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',bubbles:true})),at-performance.now());
    strike(cues[0]-350);strike(cues[0]-350);
    for(let index=0;index<12;index++)strike(cues[0]+100);
  });
  await expect(page.locator('.cal-suggested')).toHaveText(/\+[1-9]\d+ ms/,{timeout:15000});
  // Fourteen strikes: two premature (during the count-in), twelve on-beat —
  // the last two on-beat strikes find no open cue and become extras.
  await expect(page.locator('.cal-result')).toContainText('From 8 of 10 measured beats · 2 missed · 0 rejected as outliers · 4 uncounted extra hits');
  await page.getByRole('button',{name:'Apply offset'}).click();
  await expect(page.locator('.cal-value')).toHaveText(/\+[1-9]\d+ ms/);
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.getByRole('button',{name:/Start performance/})).toBeVisible();
});

onboardingTest('inconsistent calibration runs cannot overwrite the previous offset',async({page})=>{
  await page.goto('/');
  await openLatencyCalibration(page);
  await page.getByLabel('Manual offset').fill('-150');
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  await page.evaluate(()=>{
    const invoke=performance.now();
    const cues=Array.from({length:12},()=>invoke+1000);
    (window as any).rudiment.__cues=cues;
    (window as any).rudiment.startCalibration=()=>Promise.resolve(cues);
  });
  await page.getByRole('button',{name:'Start guided calibration'}).click();
  // Two practice hits and only three measured hits: below the quality gate.
  await page.evaluate(()=>{
    const cues=(window as any).rudiment.__cues;
    for(let index=0;index<5;index++)setTimeout(()=>window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',bubbles:true})),cues[0]+100-performance.now());
  });
  await expect(page.locator('.cal-warning')).toContainText('Results inconsistent',{timeout:15000});
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  // Retry restarts the same guided flow (fresh stubbed cues) without saving
  // the rejected value; the status reappears and the offset stays untouched.
  await page.evaluate(()=>{
    const invoke=performance.now();
    const cues=Array.from({length:12},()=>invoke+3000);
    (window as any).rudiment.__cues=cues;
    (window as any).rudiment.startCalibration=()=>Promise.resolve(cues);
  });
  await page.getByRole('button',{name:'Retry calibration'}).click();
  await expect(page.locator('.cal-status .cal-label')).toContainText(/Preparing|Get ready|Practice|Calibrating/,{timeout:15000});
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
  await page.getByRole('button',{name:'Cancel calibration'}).click();
  await expect(page.getByRole('button',{name:'Start guided calibration'})).toBeVisible();
  await expect(page.locator('.cal-value')).toHaveText('-150 ms');
});

test('bar selection has no surrounding lines except for keyboard focus',async({page})=>{
  await page.goto('/');
  const first=page.getByRole('button',{name:'Select bar 1',exact:true});
  await expect(first).toHaveCSS('stroke','none');
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await expect(first).toHaveAttribute('aria-pressed','true');
  await expect(first).toHaveCSS('stroke','none');
  await expect(first).toHaveCSS('fill-opacity','0.13');
  await page.keyboard.press('Tab');
  await first.focus();
  await expect(first).toBeFocused();
  await expect(first).toHaveCSS('stroke','rgb(114, 209, 189)');
  await expect(first).toHaveCSS('stroke-width','2px');
});

test('notation toggles individual bars and shares selection with the menu', async ({page}) => {
  await page.goto('/');
  await setTempo(page,'240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.locator('.score-note[data-score-bar="1"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(1);
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2',{exact:true})).toBeChecked();
  await expect(page.getByLabel('Bar 3',{exact:true})).toBeChecked();
  await page.getByLabel('Bar 4',{exact:true}).check();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(3);
  await page.getByRole('button',{name:'All bars'}).click();
  await page.getByLabel('Close bar selection').click();
  await page.setViewportSize({width:800,height:700});
  await expect.poll(()=>page.locator('#notation').evaluate(element=>Math.abs(Number(element.querySelector('svg')?.getAttribute('width'))-element.clientWidth))).toBeLessThanOrEqual(1);
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(0);
  const first=page.getByRole('button',{name:'Select bar 1',exact:true});
  await first.focus();
  await page.keyboard.press('Enter');
  await page.keyboard.press('ArrowDown');
  await page.keyboard.press('Enter');
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 1',{exact:true})).toBeChecked();
  await expect(page.getByLabel('Bar 2',{exact:true})).toBeChecked();
  await expect(page.getByLabel('Bar 3',{exact:true})).not.toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button',{name:/Start practice/}).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(0);
  await expect(page.getByRole('button',{name:/Start practice/})).toBeVisible({timeout:5000});
  const stopped=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat);
  expect(stopped).toBeGreaterThanOrEqual(7.9);
  expect(stopped).toBeLessThan(8.3);
});

test('non-contiguous selected bars play in score order and accept the first hit after every jump',async({page})=>{
  await page.addInitScript(()=>{
    const input={id:'sequence-kit',name:'Sequence Kit',manufacturer:'Rudiment',type:'input',state:'connected',connection:'open',onmidimessage:null as null|((event:unknown)=>void),onstatechange:null,open:async()=>input,close:async()=>input,addEventListener:()=>{},removeEventListener:()=>{},dispatch:(data:number[],timestamp:number)=>input.onmidimessage?.({data:new Uint8Array(data),timeStamp:timestamp})};
    const access={inputs:new Map([[input.id,input]]),outputs:new Map(),sysexEnabled:false,onstatechange:null,addEventListener:()=>{},removeEventListener:()=>{}};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    Object.assign(window,{__sequenceInput:input});
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Sequence Kit · connected');
  // The in-page recorder samples the hidden #playhead line's data-bar, which
  // mirrors only while the opt-in perfCounters channel is enabled.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.evaluate(()=>(window as any).rudiment.loadBundledFromLibrary('public/exercises/performance/medium.mid','Performance Medium'));
  await expect(page.locator('.score-note')).toHaveCount(480);
  await setTempo(page,'240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.locator('.score-note[data-score-bar="1"]').first().click();
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await page.evaluate(()=>(window as any).rudiment.scrollScoreToBeat(16));
  await page.locator('.score-note[data-score-bar="4"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(3);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 2',{exact:true})).toBeChecked();
  await expect(page.getByLabel('Bar 3',{exact:true})).toBeChecked();
  await expect(page.getByLabel('Bar 5',{exact:true})).toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await page.evaluate(()=>{
    const bridge=(window as any).rudiment,original=bridge.startAudio;
    bridge.startAudio=(options:unknown,frame:(beat:number,now:number,start:number)=>void,done:()=>void)=>original(options,(beat:number,now:number,start:number)=>{(window as any).__sequenceStart=start;frame(beat,now,start);},done);
  });
  const recordRun=async(bars:number[])=>{
    await page.evaluate((bars)=>{
    (window as any).__sequenceCheck=new Promise(resolve=>{
      const transitions:Array<{bar:number,time:number}>=[],hits:Array<{bar:number,judgement:string|null}>=[];
      const targets=[...bars,...bars].map((bar,index)=>({beat:4+index*4,bar,source:bar*4}));
      let started=false,index=0,pending:(typeof targets[number]&{deadline:number})|null=null;
      const deadline=performance.now()+12000;
      const frame=()=>{
        const diagnostics=(window as any).rudiment.audioDiagnostics();
        if(diagnostics.activeRun){
          started=true;
          const bar=Number(document.querySelector('#playhead')?.getAttribute('data-bar'));
          if(diagnostics.currentBeat>targets[0].beat&&Number.isFinite(bar)&&transitions.at(-1)?.bar!==bar)transitions.push({bar,time:performance.now()});
          if(pending){
            const judgement=document.querySelector(`.score-note[data-beat="${pending.source}"]`)?.getAttribute('data-judgement')??null;
            if(judgement||performance.now()>=pending.deadline){hits.push({bar:pending.bar,judgement});pending=null;}
          }
          const target=targets[index];
          if(target&&!pending&&diagnostics.currentBeat>=target.beat+.02){
            const timestamp=(window as any).__sequenceStart+(target.beat-4)*250;
            (window as any).__sequenceInput.dispatch([0x99,38,108],timestamp);
            pending={...target,deadline:performance.now()+200};index++;
          }
        }
        if((started&&!diagnostics.activeRun)||performance.now()>deadline){resolve({transitions,hits});return;}
        requestAnimationFrame(frame);
      };
      requestAnimationFrame(frame);
    });
    },bars);
    await page.getByRole('button',{name:/Start practice/}).click();
    const result=await page.evaluate(()=>(window as any).__sequenceCheck as Promise<{transitions:Array<{bar:number,time:number}>,hits:Array<{bar:number,judgement:string|null}>}>);
    expect(result.transitions.map(item=>item.bar)).toEqual([...bars,...bars]);
    for(let index=1;index<result.transitions.length;index++){
      expect(result.transitions[index].time-result.transitions[index-1].time).toBeGreaterThan(850);
      expect(result.transitions[index].time-result.transitions[index-1].time).toBeLessThan(1150);
    }
    expect(result.hits).toHaveLength(bars.length*2);
    for(const hit of result.hits)expect(hit.judgement!==null&&/perfect|good|early|late/.test(hit.judgement),JSON.stringify(result)).toBe(true);
  };
  await recordRun([1,2,4]);
  await page.evaluate(()=>(window as any).rudiment.scrollScoreToBeat(8));
  await page.locator('.score-note[data-score-bar="2"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  await page.getByLabel('Select bars').click();
  await expect(page.getByLabel('Bar 3',{exact:true})).not.toBeChecked();
  await page.getByLabel('Close bar selection').click();
  await recordRun([1,4]);
  await selectLoops(page, '1');
  await page.getByLabel('Select bars').click();
  await page.getByRole('button',{name:'All bars'}).click();
  await page.getByLabel('Close bar selection').click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(0);
  await expect(page.getByRole('button',{name:/Start performance/})).toBeVisible();
});

test('selecting notation during a run pauses and preserves feedback until the new selection is started',async({page})=>{
  await page.goto('/');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(.1);
  await page.keyboard.press('j');
  await expect(page.locator('.score-note[data-judgement], .unmatched-hit-marker').first()).toBeVisible();
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await expect(page.getByRole('button',{name:'Start selected bars'})).toBeVisible();
  await expect(page.locator('.score-note[data-judgement], .unmatched-hit-marker').first()).toBeVisible();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(1);
  await page.getByRole('button',{name:'Start selected bars'}).click();
  await expect(page.getByRole('button',{name:'Pause'})).toBeVisible();
  await expect(page.locator('.score-note[data-judgement], .unmatched-hit-marker')).toHaveCount(0);
});

test.describe('touch notation selection',()=>{
  test.use({hasTouch:true,viewport:{width:412,height:915}});
  test('tapping two bars toggles individual selections',async({page})=>{
    await page.goto('/');
    await page.locator('.score-note[data-score-bar="0"]').first().tap();
    await page.locator('.score-note[data-score-bar="1"]').first().tap();
    await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
    await page.getByLabel('Select bars').tap();
    await expect(page.getByLabel('Bar 1',{exact:true})).toBeChecked();
    await expect(page.getByLabel('Bar 2',{exact:true})).toBeChecked();
  });
  test('loop popover selection keeps no pointer outline after touch',async({page})=>{
    await page.goto('/');
    const trigger=page.locator('#loop-control-trigger');
    await trigger.tap();
    await expect(page.getByRole('dialog',{name:'Loop count'})).toBeVisible();
    await page.getByRole('button',{name:'4 LOOPS',exact:true}).tap();
    await expect(trigger).toHaveCSS('outline-style','none');
    await page.locator('#notation').tap({position:{x:4,y:4}});
    await expect(trigger).toHaveCSS('outline-style','none');
  });
});

test('a keyboard hit dismisses Statistics without starting practice', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Stats' }).click();
  const stats = page.getByRole('dialog', { name: 'Performance history' });
  await expect(stats).toBeVisible();
  // The dialog moves focus on its next frame; wait for that before simulating
  // focus leaving the modal so a later deferred focus cannot race Space.
  await expect(page.locator('#stats-close')).toBeFocused();
  await page.evaluate(()=>(document.activeElement as HTMLElement | null)?.blur());
  await page.keyboard.press('Space');
  await expect(stats).toBeVisible();
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await page.keyboard.press('Shift+Tab');
  await expect.poll(() => page.evaluate(() => document.querySelector('#stats-dialog')?.contains(document.activeElement) ?? false)).toBe(true);
  await page.keyboard.press('j');
  await expect(stats).toHaveCount(0);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Stats' })).toBeFocused();
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('demo hits complete through scoring and persist locally', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise(resolve => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise(resolve => setTimeout(resolve, 125));
    }
  });
  const resultDialog=page.getByRole('dialog',{name:'Session Complete'});
  await expect(resultDialog).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).not.toHaveCount(0);
  await expect(resultDialog.getByText('SESSION SAVED · LOCALLY')).toHaveCount(0);
  await expect(resultDialog.getByRole('heading', { name: 'Session Complete' })).toBeVisible();
  await expect(resultDialog.locator('.score-summary-card')).toBeVisible();
  await expect(resultDialog.locator('.new-high-score')).toBeHidden();
  const breakdown=resultDialog.locator('.breakdown-row');
  await expect(breakdown).toHaveCount(5);
  await expect(breakdown.first()).toContainText('/ 32');
  for(const [index,label] of ['Perfect','Good','Early','Late','Missed'].entries())await expect(breakdown.nth(index).locator('span')).toContainText(label);
  const legendColours=await page.locator('.timing-key i').evaluateAll(elements=>elements.map(element=>getComputedStyle(element).backgroundColor));
  const resultColours=await breakdown.locator('span i').evaluateAll(elements=>elements.map(element=>getComputedStyle(element).backgroundColor));
  expect(resultColours.slice(0,4)).toEqual(legendColours.slice(0,4));
  expect(resultColours[4]).toBe('rgb(255, 112, 104)'); // Contrast-adjusted red on the chart track.
  await expect(resultDialog.locator('.progress-chart')).toBeVisible();
  await expect(resultDialog.locator('.progress-point')).toHaveCount(1);
  await expect(resultDialog.locator('.progress-session-tick')).toHaveCount(1);
  await expect(resultDialog.locator('.progress-session-label')).toHaveCount(0);
  await expect(resultDialog.getByText(/Average offset|Mean absolute error|Timing variability|Focus for next time/i)).toHaveCount(0);
  const resultModalLayout=await resultDialog.evaluate(element=>({clientWidth:element.clientWidth,scrollWidth:element.scrollWidth,overflow:getComputedStyle(element).overflow}));
  expect(resultModalLayout.scrollWidth).toBeLessThanOrEqual(resultModalLayout.clientWidth);
  expect(resultModalLayout.overflow).toBe('hidden');
  const resultCloseChrome=await resultDialog.getByRole('button',{name:'Close session results'}).evaluate(element=>{const style=getComputedStyle(element);return {width:style.width,height:style.height,borderRadius:style.borderRadius,background:style.backgroundColor,borderColor:style.borderTopColor};});
  await expect(resultDialog.getByText('Single Paradiddle · 240 BPM', { exact:true })).toBeVisible();
  await expect(page.locator('.workspace')).toBeVisible();
  const overlayBounds=await page.evaluate(()=>{
    const overlay=document.querySelector('.result-backdrop')!.getBoundingClientRect();
    const modal=document.querySelector('.results-modal')!.getBoundingClientRect();
    return {viewport:{width:innerWidth,height:innerHeight},overlay:{x:overlay.x,y:overlay.y,width:overlay.width,height:overlay.height},modal:{x:modal.x,y:modal.y,width:modal.width,height:modal.height}};
  });
  expect(overlayBounds.overlay.x).toBe(0);
  expect(overlayBounds.overlay.y).toBe(0);
  expect(overlayBounds.overlay.width).toBe(overlayBounds.viewport.width);
  expect(overlayBounds.overlay.height).toBe(overlayBounds.viewport.height);
  expect(overlayBounds.modal.width).toBeLessThan(overlayBounds.viewport.width);
  expect(overlayBounds.modal.width/overlayBounds.viewport.width).toBeGreaterThanOrEqual(.75);
  expect(overlayBounds.modal.width).toBeLessThanOrEqual(1200);
  for(const height of [900,800,700]){
    await page.setViewportSize({width:1440,height});
    const layout=await resultDialog.evaluate(element=>{
      const modal=element.getBoundingClientRect();
      const header=element.querySelector('.summary-header')!.getBoundingClientRect();
      const content=element.querySelector<HTMLElement>('.summary-content')!;
      const chart=element.querySelector('.progress-chart')!.getBoundingClientRect();
      const card=element.querySelector('.progress-card')!.getBoundingClientRect();
      const actions=element.querySelector('.result-actions')!.getBoundingClientRect();
      return {
        modalTop:modal.top,modalBottom:modal.bottom,headerTop:header.top,
        contentFits:content.scrollHeight<=content.clientHeight,
        chartHeight:chart.height,chartWidth:chart.width,cardWidth:card.width,
        actionsBottom:actions.bottom,
      };
    });
    expect(layout.modalTop).toBeGreaterThanOrEqual(0);
    expect(layout.modalBottom).toBeLessThanOrEqual(height);
    expect(layout.headerTop).toBeGreaterThanOrEqual(layout.modalTop);
    expect(layout.contentFits).toBe(true);
    expect(layout.chartHeight).toBeGreaterThanOrEqual(150);
    expect(layout.chartHeight).toBeLessThanOrEqual(180);
    expect(layout.chartWidth).toBeGreaterThan(layout.cardWidth-50);
    expect(layout.actionsBottom).toBeLessThan(layout.modalBottom);
  }
  await page.screenshot({ path: 'artifacts/completed-result.png', fullPage: true });
  await page.setViewportSize({width:412,height:915});
  const narrowResultLayout=await resultDialog.evaluate(element=>({clientWidth:element.clientWidth,scrollWidth:element.scrollWidth,clientHeight:element.clientHeight,scrollHeight:element.scrollHeight,rect:element.getBoundingClientRect().toJSON()}));
  expect(narrowResultLayout.scrollWidth).toBeLessThanOrEqual(narrowResultLayout.clientWidth);
  expect(narrowResultLayout.rect.x).toBeGreaterThanOrEqual(5);
  expect(narrowResultLayout.rect.right).toBeLessThanOrEqual(407);
  await expect(resultDialog.getByRole('button',{name:'Perform again'})).toBeInViewport();
  await page.setViewportSize({width:412,height:600});
  const shortMobileContent=await resultDialog.locator('.summary-content').evaluate(element=>element.scrollHeight>element.clientHeight);
  expect(shortMobileContent).toBe(true);
  await expect(resultDialog.getByRole('button',{name:'Back to score'})).toBeInViewport();
  await expect(resultDialog.getByRole('button',{name:'Perform again'})).toBeInViewport();
  await page.setViewportSize({width:2168,height:522});
  const shallowResultLayout=await resultDialog.evaluate(element=>{
    const modal=element.getBoundingClientRect();
    const header=element.querySelector('.summary-header')!.getBoundingClientRect();
    const content=element.querySelector<HTMLElement>('.summary-content')!;
    const actions=element.querySelector<HTMLElement>('.result-actions')!.getBoundingClientRect();
    return {
      clientHeight:element.clientHeight,
      scrollHeight:element.scrollHeight,
      clientWidth:element.clientWidth,
      scrollWidth:element.scrollWidth,
      contentScrolls:content.scrollHeight>content.clientHeight,
      headerFits:header.top>=modal.top&&header.bottom<=modal.bottom,
      actionsFit:actions.top>=modal.top&&actions.bottom<=modal.bottom,
    };
  });
  expect(shallowResultLayout.scrollHeight).toBeLessThanOrEqual(shallowResultLayout.clientHeight);
  expect(shallowResultLayout.scrollWidth).toBeLessThanOrEqual(shallowResultLayout.clientWidth);
  expect(shallowResultLayout.contentScrolls).toBe(true);
  expect(shallowResultLayout.headerFits).toBe(true);
  expect(shallowResultLayout.actionsFit).toBe(true);
  await page.setViewportSize({width:915,height:412});
  const landscapeResultLayout=await resultDialog.evaluate(element=>({clientHeight:element.clientHeight,scrollHeight:element.scrollHeight,clientWidth:element.clientWidth,scrollWidth:element.scrollWidth}));
  expect(landscapeResultLayout.scrollWidth).toBeLessThanOrEqual(landscapeResultLayout.clientWidth);
  await page.setViewportSize({width:1440,height:900});
  const pageUrl=page.url();
  await resultDialog.getByRole('button',{name:'Close session results'}).click();
  await expect(page.locator('.result-backdrop')).toBeHidden();
  // The completed attempt's feedback stays on the score for review until the
  // next performance starts.
  await expect(page.locator('.score-note[data-judgement]')).not.toHaveCount(0);
  await expect(page.getByRole('button',{name:/Start performance/})).toBeVisible();
  await expect(page.getByRole('button',{name:/Pause/})).toHaveCount(0);
  expect(page.url()).toBe(pageUrl);
  await page.keyboard.press('j');
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await expect(page.locator('.workspace')).toBeVisible();
  expect(page.url()).toBe(pageUrl);
  await page.getByRole('button',{name:/Restart/}).click();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await expect(page.getByRole('button',{name:/Start performance/})).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  await page.getByRole('button',{name:/Pause/}).click();
  await page.reload();
  await page.evaluate(() => window.scrollTo(0, 0));

  await page.reload();
  await page.getByRole('button',{name:/MIDI library/}).click();
  const library=page.getByRole('dialog',{name:'MIDI library'});
  await expect(library).toBeVisible();
  const libraryCloseChrome=await library.getByRole('button',{name:'Close MIDI library'}).evaluate(element=>{const style=getComputedStyle(element);return {width:style.width,height:style.height,borderRadius:style.borderRadius,background:style.backgroundColor,borderColor:style.borderTopColor};});
  expect(resultCloseChrome).toEqual(libraryCloseChrome);
  await library.getByRole('button',{name:'Close MIDI library'}).click();
  await page.getByRole('button',{name:'Stats'}).click();
  const stats=page.getByRole('dialog',{name:'Performance history'});
  await expect(stats).toBeVisible();
  await expect(stats).toContainText('1');
  const statsMetrics=stats.locator('.stats-overview article');
  for(const [index,label] of ['PERFECT HITS','GOOD HITS','EARLY HITS','LATE HITS','MISSED NOTES'].entries())await expect(statsMetrics.nth(index+3).locator('span')).toHaveText(label);
  await expect(stats.locator('.stats-recent')).toContainText(/\d+ perfect, \d+ good, \d+ early, \d+ late, \d+ missed/);
  await expect(page.getByRole('button',{name:'Close statistics'})).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(stats).toHaveCount(0);
  await expect(page.getByRole('button',{name:'Stats'})).toBeFocused();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByText('1 completed performance(s) stored only in this browser.')).toBeVisible();
});

test('progress chart uses persisted scores for the same exercise and tempo',async({page})=>{
  await page.goto('/');
  await page.evaluate(async()=>new Promise<void>((resolve,reject)=>{
    const request=indexedDB.open('rudiment');
    request.onupgradeneeded=()=>{if(!request.result.objectStoreNames.contains('sessions'))request.result.createObjectStore('sessions',{keyPath:'id'});};
    request.onerror=()=>reject(request.error);
    request.onsuccess=()=>{
      const db=request.result,transaction=db.transaction('sessions','readwrite'),store=transaction.objectStore('sessions');
      for(const [index,score] of [42,58,67].entries())store.put({
        id:`seed-${index}`,endedAt:`2026-11-10T18:0${index}:00Z`,exerciseId:'single-paradiddle',exerciseTitle:'Single Paradiddle',exerciseHash:'builtin-paradiddle-v1',bpm:240,inputMode:'demo',scoringVersion:'v4',toleranceMs:60,latencyMs:0,
        summary:{score,matched:32,expected:32,missed:0,extras:0,wrong_instrument:0,mean_abs_error_ms:20,signed_mean_error_ms:0,timing_consistency_ms:10,scoring_version:'v4',results:[]},
        observed:[],schemaVersion:1,mode:'performance'
      });
      transaction.oncomplete=()=>resolve();transaction.onerror=()=>reject(transaction.error);
    };
  }));
  await page.reload();
  await setTempo(page, '240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await page.evaluate(async()=>{
    await new Promise(resolve=>setTimeout(resolve,165));
    for(let index=0;index<32;index++){
      window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',bubbles:true}));
      await new Promise(resolve=>setTimeout(resolve,125));
    }
  });
  const resultDialog=page.getByRole('dialog',{name:'Session Complete'});
  await expect(resultDialog.locator('.progress-point')).toHaveCount(4);
  await expect(resultDialog.locator('.progress-session-tick')).toHaveCount(4);
  await expect(resultDialog.locator('.progress-session-label')).toHaveCount(0);
  await expect(resultDialog.locator('.progress-line')).toHaveAttribute('points',/\s/);
  await expect(resultDialog.locator('.progress-point.latest')).toHaveCount(1);
  const currentScore=Number(await resultDialog.locator('.summary-score strong').textContent());
  if(currentScore>67)await expect(resultDialog.locator('.new-high-score')).toBeVisible();
  else await expect(resultDialog.locator('.new-high-score')).toBeHidden();
});

test('an existing version 2 database upgrades to version 4 and keeps its sessions',async({page})=>{
  await page.addInitScript(()=>{
    const request=indexedDB.open('rudiment',2);
    request.onupgradeneeded=()=>{
      const db=request.result;
      if(!db.objectStoreNames.contains('sessions'))db.createObjectStore('sessions',{keyPath:'id'});
      if(!db.objectStoreNames.contains('settings'))db.createObjectStore('settings',{keyPath:'key'});
      if(!db.objectStoreNames.contains('imports'))db.createObjectStore('imports',{keyPath:'hash'});
      if(!db.objectStoreNames.contains('profiles'))db.createObjectStore('profiles',{keyPath:'id'});
    };
    request.onsuccess=()=>{
      const db=request.result,transaction=db.transaction('sessions','readwrite');
      transaction.objectStore('sessions').put({
        id:'legacy-v2',endedAt:'2026-11-10T18:00:00Z',exerciseId:'single-paradiddle',exerciseTitle:'Single Paradiddle',exerciseHash:'builtin-paradiddle-v1',bpm:120,inputMode:'demo',scoringVersion:'v4',toleranceMs:60,latencyMs:0,
        summary:{score:73,matched:32,expected:32,missed:0,extras:0,wrong_instrument:0,mean_abs_error_ms:20,signed_mean_error_ms:0,timing_consistency_ms:10,scoring_version:'v4',results:[{expected_id:'a'}]},
        observed:[{timestamp_ms:10}],schemaVersion:1,mode:'performance'
      });
      transaction.oncomplete=()=>db.close();
    };
  });
  await page.goto('/');
  const stored=await page.evaluate(async()=>{
    const db=await new Promise<IDBDatabase>((resolve,reject)=>{
      const request=indexedDB.open('rudiment');
      request.onerror=()=>reject(request.error);
      request.onsuccess=()=>resolve(request.result);
    });
    const version=db.version,stores=Array.from(db.objectStoreNames);
    const sessions=await new Promise<any[]>((resolve,reject)=>{
      const request=db.transaction('sessions','readonly').objectStore('sessions').getAll();
      request.onerror=()=>reject(request.error);
      request.onsuccess=()=>resolve(request.result);
    });
    db.close();
    return {version,stores,sessions};
  });
  expect(stored.version).toBe(4);
  expect(stored.stores).toContain('sessionDetails');
  expect(stored.stores).toContain('warmUpSessions');
  const legacy=stored.sessions.find(session=>session.id==='legacy-v2');
  expect(legacy?.observed).toEqual([{timestamp_ms:10}]);
  expect(legacy?.summary.results).toEqual([{expected_id:'a'}]);
  await expect.poll(()=>page.evaluate(async()=>(await (window as any).rudiment.loadSessions()).some((session:any)=>session.id==='legacy-v2'&&session.summary.score===73))).toBe(true);
});

test('startup pages 1,000 mixed sessions and bounds legacy inline detail',async({page})=>{
  const legacy=500,compact=500,hitsPerLegacy=40;
  await page.addInitScript(({legacy,compact,hitsPerLegacy})=>{
    const observed=Array.from({length:hitsPerLegacy},(_,index)=>({timestamp_ms:1000+index*10}));
    const results=Array.from({length:hitsPerLegacy},(_,index)=>({expected_id:`note-${index}`}));
    const base=(index:number):any=>({
      id:`session-${String(index).padStart(4,'0')}`,endedAt:new Date(Date.UTC(2026,0,1,0,0,index)).toISOString(),
      exerciseId:'single-paradiddle',exerciseTitle:'Single Paradiddle',exerciseHash:'builtin-paradiddle-v1',bpm:120,inputMode:'demo',scoringVersion:'v4',toleranceMs:60,latencyMs:0,
      summary:{score:90,matched:hitsPerLegacy,expected:hitsPerLegacy,missed:0,extras:0,wrong_instrument:0,mean_abs_error_ms:20,signed_mean_error_ms:0,timing_consistency_ms:10,scoring_version:'v4',results:[]},
      observed:[],schemaVersion:2,mode:'performance'
    });
    const request=indexedDB.open('rudiment',2);
    request.onupgradeneeded=()=>{
      const db=request.result;
      if(!db.objectStoreNames.contains('sessions'))db.createObjectStore('sessions',{keyPath:'id'});
      if(!db.objectStoreNames.contains('settings'))db.createObjectStore('settings',{keyPath:'key'});
      if(!db.objectStoreNames.contains('imports'))db.createObjectStore('imports',{keyPath:'hash'});
      if(!db.objectStoreNames.contains('profiles'))db.createObjectStore('profiles',{keyPath:'id'});
    };
    request.onsuccess=()=>{
      const db=request.result,transaction=db.transaction('sessions','readwrite'),store=transaction.objectStore('sessions');
      for(let index=0;index<legacy;index++){
        const record=base(index);
        record.observed=observed;
        record.summary.results=results;
        store.put(record);
      }
      for(let index=legacy;index<legacy+compact;index++){
        const record=base(index);
        record.aggregates={perfect:30,good:10,early:0,late:0,mastery:false,stars:3};
        store.put(record);
      }
      transaction.oncomplete=()=>db.close();
    };
  },{legacy,compact,hitsPerLegacy});
  await page.goto('/');
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.sessionLoadStats().finished),{timeout:30000}).toBe(true);
  const stats=await page.evaluate(()=>(window as any).rudiment.sessionLoadStats());
  expect(stats.records).toBe(legacy+compact);
  // Startup never materialises more than one page of raw records (20).
  expect(stats.peakRecords).toBeLessThanOrEqual(20);
  const totalDetailBytes=legacy*hitsPerLegacy*(525+377);
  expect(stats.detailBytes).toBe(totalDetailBytes);
  expect(stats.peakDetailBytes*10).toBeLessThan(totalDetailBytes);
  const evidence=await page.evaluate(async()=>{
    const db=await new Promise<IDBDatabase>((resolve,reject)=>{
      const request=indexedDB.open('rudiment');
      request.onerror=()=>reject(request.error);
      request.onsuccess=()=>resolve(request.result);
    });
    const sessions=await new Promise<any[]>((resolve,reject)=>{
      const request=db.transaction('sessions','readonly').objectStore('sessions').getAll();
      request.onerror=()=>reject(request.error);
      request.onsuccess=()=>resolve(request.result);
    });
    db.close();
    let retainedCompactBytes=0,legacyInlineRecords=0;
    for(const record of sessions){
      const {observed,summary,...rest}=record;
      retainedCompactBytes+=JSON.stringify({...rest,observed:[],summary:{...summary,results:[]}}).length;
      if((observed?.length??0)>0||(summary?.results?.length??0)>0)legacyInlineRecords+=1;
    }
    return {retainedCompactBytes,legacyInlineRecords};
  });
  // Retained history is compact even though legacy records stay inline in the
  // store (their detail is preserved, not deleted).
  expect(evidence.legacyInlineRecords).toBe(legacy);
  expect(evidence.retainedCompactBytes).toBeLessThan(4*1024*1024);
  console.log(`issue 380 startup: ${stats.records} sessions, peak ${stats.peakRecords} records / ${stats.peakDetailBytes} detail B of ${stats.detailBytes} B, retained compact ${evidence.retainedCompactBytes} B`);
});

test('one drum hit dismisses results and a second hit starts the next run',async({page})=>{
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await page.evaluate(async () => {
    await new Promise(resolve => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise(resolve => setTimeout(resolve, 125));
    }
  });
  await expect(page.getByRole('dialog',{name:'Session Complete'})).toBeVisible();
  await page.keyboard.press('j');
  await expect(page.getByRole('dialog',{name:'Session Complete'})).toBeVisible();
  await page.waitForTimeout(550);
  await page.keyboard.press('j');
  await expect(page.locator('.result-backdrop')).toBeHidden();
  // One hit dismisses the results; the completed attempt's feedback is still
  // available for review and is cleared only when the next run starts.
  await expect(page.locator('.score-note[data-judgement]')).not.toHaveCount(0);
  await expect(page.getByRole('button',{name:/Start performance/})).toBeVisible();
  await expect(page.getByRole('button',{name:/Pause/})).toHaveCount(0);
  await page.keyboard.press('j');
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await page.getByRole('button',{name:/Restart/}).click();
});

test('a completed performance keeps its note feedback until the next performance starts', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  await page.evaluate(async () => {
    await new Promise(resolve => setTimeout(resolve, 165));
    for (let i = 0; i < 32; i++) {
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      await new Promise(resolve => setTimeout(resolve, 125));
    }
  });
  const resultDialog = page.getByRole('dialog', { name: 'Session Complete' });
  await expect(resultDialog).toBeVisible();
  const judged = page.locator('.score-note[data-judgement]');
  const completedFeedback = await judged.count();
  expect(completedFeedback).toBeGreaterThan(0);

  // Dismissing the results leaves every per-note judgement (hits, misses and
  // early/late indicators) in the exercise display for review.
  await resultDialog.getByRole('button', { name: 'Back to score' }).click();
  await expect(page.locator('.result-backdrop')).toBeHidden();
  await expect(judged).toHaveCount(completedFeedback);

  // The next performance starts by clearing the previous attempt's feedback.
  // A two-bar count-in gives a deterministic window in which no new feedback
  // can have been collected yet.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '2');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByRole('button', { name: /Start performance/ }).click();
  expect(await judged.count()).toBe(0);

  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('a drum hit starts practice from idle',async({page})=>{
  await page.goto('/');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.keyboard.press('j');
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await expect(page.locator('.result-backdrop')).toBeHidden();
  await page.getByRole('button',{name:/Restart/}).click();
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
});

test('a drum hit starts the selected bars after changing loops during playback',async({page})=>{
  await page.addInitScript(()=>{
    const input={id:'issue-442-kit',name:'Issue 442 Kit',manufacturer:'Rudiment',type:'input',state:'connected',connection:'open',onmidimessage:null as null|((event:unknown)=>void),onstatechange:null,open:async()=>input,close:async()=>input,addEventListener:()=>{},removeEventListener:()=>{},dispatch:(data:number[],timestamp=performance.now())=>input.onmidimessage?.({data:new Uint8Array(data),timeStamp:timestamp})};
    const access={inputs:new Map([[input.id,input]]),outputs:new Map(),sysexEnabled:false,onstatechange:null,addEventListener:()=>{},removeEventListener:()=>{}};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    Object.assign(window,{__issue442Input:input});
  });
  const hit=()=>page.evaluate(()=>(window as unknown as {__issue442Input:{dispatch(data:number[]):void}}).__issue442Input.dispatch([0x99,38,108]));
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Issue 442 Kit · connected');
  await setTempo(page,'120');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page,'0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  // The existing normal drum-hit start from idle stays intact.
  await hit();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  // Opening the loop settings during playback pauses into the ready state.
  await page.locator('#loop-control-trigger').click();
  await expect(page.getByRole('button',{name:'Resume'})).toBeVisible();
  // A hit while the loop dialog is open must not start playback.
  await hit();
  await expect(page.getByRole('button',{name:/Pause/})).toHaveCount(0);
  await page.getByRole('button',{name:'2 LOOPS',exact:true}).click();
  await expect(page.getByRole('button',{name:'Start selected bars'})).toBeVisible();
  // Returning to the exercise, a drum hit starts the changed loop config
  // through the same path as the on-screen Play button.
  await hit();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  await page.getByRole('button',{name:/Pause/}).click();
});

test('held keyboard auto-repeat is not recorded as evenly spaced drum strikes',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    for(let index=0;index<4;index++)window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',repeat:true,bubbles:true}));
  });
  await expect(page.getByRole('button',{name:/Start practice/})).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await page.evaluate(()=>window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',bubbles:true})));
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
});

test('a run with no drum input never shows hit circles',async({page})=>{
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start performance/}).click();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await expect(page.locator('.judgement-halo')).toHaveCount(0);
  await expect(page.locator('.score-note[data-judgement="missed"]')).toHaveCount(0);
  await expect(page.locator('.missed-note-marker')).toHaveCount(0);
  await expect(page.locator('.judgement-halo')).toHaveCount(0);
  await expect(page.getByRole('dialog',{name:'Session Complete'})).toBeVisible({timeout:10000});
  await expect(page.locator('.judgement-halo')).toHaveCount(0);
  await expect(page.locator('.missed-note-marker')).toHaveCount(0);
});

// The 70-entry engraving walk performs real engraving work for the whole
// catalogue, which fills most of a single test's 30 s budget on its own; under
// fully-parallel CI load it was killed at the last entry (PR #135). Split the
// manifest across sibling chunk tests so each keeps a wide timing margin while
// every entry still receives the identical per-entry assertions.
const manifest = JSON.parse(readFileSync('web/public/exercises/rudiments/manifest.json', 'utf8')) as {schema_version:number;exercises:Array<{
    id:string;
    title:string;
    meter:string;
    bars:number;
    starting_bpm:number;
    note_count:number;
  }>};
const ENGRAVE_CHUNK_SIZE = 10;

for (let engraveChunkStart = 0; engraveChunkStart < manifest.exercises.length; engraveChunkStart += ENGRAVE_CHUNK_SIZE) {
  const engraveChunk = manifest.exercises.slice(engraveChunkStart, engraveChunkStart + ENGRAVE_CHUNK_SIZE);
  test(`every built-in catalogue entry matches the versioned manifest when engraved (entries ${engraveChunkStart + 1}-${engraveChunkStart + engraveChunk.length})`, async ({ page }) => {
    await page.goto('/');
    expect(manifest.schema_version).toBe(1);
    expect(manifest.exercises).toHaveLength(70);
    const trigger = page.locator('#midi-library-trigger');
    await trigger.click();
    const dialog = page.getByRole('dialog', { name: 'MIDI library' });
    await expect(dialog.locator('.bundled-entry')).toHaveCount(70);
    await page.keyboard.press('Tab');
    await expect.poll(() => page.evaluate(() => document.querySelector('#midi-library-dialog')?.contains(document.activeElement) ?? false)).toBe(true);
    await dialog.getByRole('button', { name: 'Close MIDI library' }).click();

    for (const piece of engraveChunk) {
      await trigger.click();
      // Locate by the engraved stable title rather than the manifest index:
      // the library presents PAS rudiments in learning order (issue 122).
      const titles = await dialog.locator('.bundled-entry strong').allTextContents();
      const index = titles.findIndex((title) => title.trim() === piece.title);
      expect(index, `catalogued entry "${piece.title}" is displayed`).toBeGreaterThanOrEqual(0);
      const entry = dialog.locator('.bundled-entry').nth(index);
      await expect(entry.locator('strong')).toHaveText(piece.title);
      await entry.locator('.library-load').click();
      await expect(page.locator('.exercise-heading strong')).toHaveText(piece.title);
      await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue(String(piece.starting_bpm));
      // The manifest counts note events. Simultaneous onsets (kick under snare)
      // engrave as one chord note group, so groups are fewer than events; every
      // note event still owns exactly one engraved notehead.
      await expect(page.locator('.score-note .vf-notehead')).toHaveCount(piece.note_count);
      await expect(page.locator('#notation svg')).toHaveAttribute('data-system-count', String(piece.bars));
      await expect(page.locator('#notation svg')).toHaveAttribute('data-bars-per-line', '1');
      await expect(page.locator('#notation')).toContainText('R');
      await expect(page.locator('#notation')).toContainText('L');
      await expect(page.locator('.warning-row')).toHaveCount(0);
    }
  });
}

test('built-in and personal MIDI import paths remain distinct and broken files explain failure', async ({ page }) => {
  await page.goto('/');
  const libraryTrigger = page.locator('#midi-library-trigger');
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  await libraryTrigger.click();
  await expect(libraryDialog.getByRole('button',{name:'Import MIDI'})).toBeVisible();
  await expect(libraryDialog.getByRole('button',{name:'Close MIDI library'})).toBeFocused();
  await expect(page.getByRole('button',{name:'Delete Single Paradiddle.mid'})).toHaveCount(0);
  await libraryDialog.locator('.bundled-entry .library-load').filter({ hasText: 'Single Paradiddle - startup' }).click();
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.exercise-heading strong')).toHaveText('Single Paradiddle - startup');
  await expect(page.locator('.score-note')).toHaveCount(32);
  await expect(page.locator('#notation')).toContainText('R');
  await expect(page.locator('#notation')).toContainText('L');
  await expect(page.locator('.warning-row')).toHaveCount(0);
  await expect(page.locator('.score-meta .file-details')).toHaveCount(0);
  await expect(page.locator('.score-file-info')).toHaveCount(0);
  await libraryTrigger.click();
  const currentFile=libraryDialog.getByLabel('Current file information');
  await expect(currentFile).toContainText('Single Paradiddle');
  await expect(currentFile).toContainText('1 playable drum track');
  await expect(currentFile.getByLabel('Drum track')).toBeHidden();
  await libraryDialog.getByRole('button',{name:'Close MIDI library'}).click();

  const quarterChooser=page.waitForEvent('filechooser');
  await libraryTrigger.click();
  await libraryDialog.getByRole('button',{name:'Import MIDI'}).click();
  await expect(libraryDialog).toBeVisible();
  await (await quarterChooser).setFiles('web/public/exercises/quarter-note-reference.mid');
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.getByText('quarter-note-reference',{exact:true}).first()).toBeVisible();
  await expect(page.getByText('MIDI imported — review sticking and press Start',{exact:true})).toHaveCount(0);
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(page.locator('.warning-row')).toHaveCount(0);
  await expect(page.locator('.score-meta .file-details')).toHaveCount(0);
  await libraryTrigger.click();
  const importedFile=libraryDialog.getByLabel('Current file information');
  await expect(importedFile).toContainText('quarter-note-reference');
  await expect(importedFile).toContainText('1 playable drum track');
  await expect(importedFile.getByLabel('Drum track')).toBeHidden();
  await libraryDialog.getByLabel('Current file information').waitFor({state:'visible'});
  await expect(libraryDialog.getByRole('button',{name:/File information/})).toHaveCount(0);
  await libraryDialog.getByRole('button',{name:'Close MIDI library'}).click();
  await expect.poll(() => page.evaluate(() => new Promise<number>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const count = request.result.transaction('imports').objectStore('imports').count();
      count.onerror = () => reject(count.error);
      count.onsuccess = () => resolve(count.result);
    };
  }))).toBeGreaterThanOrEqual(1);
  await libraryTrigger.click();
  await expandLibraryFilters(page);await libraryDialog.getByLabel('Exercise source').selectOption('Your imports');
  await expect(libraryDialog.locator('.personal-library-card .library-load')).toContainText('quarter-note-reference.mid');
  await expandLibraryFilters(page);await libraryDialog.getByLabel('Exercise source').selectOption('All');
  await expect(libraryDialog.locator('.bundled-entry .library-load')).toHaveCount(70);
  await expect(libraryDialog.locator('.personal-library-card .library-load')).toHaveCount(1);
  await page.locator('.library-backdrop').click({position:{x:5,y:5}});
  await expect(libraryDialog).toHaveCount(0);
  await libraryTrigger.click();
  await libraryDialog.locator('.bundled-entry .library-load').filter({ hasText: 'Single Paradiddle - startup' }).click();
  await expect(page.locator('.score-note')).toHaveCount(32);
  await expect(libraryDialog).toHaveCount(0);
  await libraryTrigger.click();
  await libraryDialog.locator('.personal-library-card .library-load').click();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(libraryDialog).toHaveCount(0);
  await page.reload();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect.poll(() => page.evaluate(() => new Promise<number>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const count = request.result.transaction('imports').objectStore('imports').count();
      count.onerror = () => reject(count.error);
      count.onsuccess = () => resolve(count.result);
    };
  }))).toBeGreaterThanOrEqual(1);
  await libraryTrigger.click();
  const deleteImport=libraryDialog.getByRole('button',{name:'Delete quarter-note-reference.mid'});
  await deleteImport.click();
  const deleteDialog=page.getByRole('alertdialog',{name:'Delete MIDI file?'});
  await expect(deleteDialog).toBeVisible();
  await expect(deleteDialog).toContainText('quarter-note-reference.mid');
  await expect(deleteDialog.getByRole('button',{name:'Cancel'})).toBeFocused();
  await deleteDialog.getByRole('button',{name:'Cancel'}).click();
  await expect(deleteDialog).toHaveCount(0);
  await expect(deleteImport).toBeFocused();
  await expect(libraryDialog.locator('.personal-library-card .library-load')).toContainText('quarter-note-reference.mid');
  await deleteImport.click();
  await expect(deleteDialog).toBeVisible();
  await expect(deleteDialog.getByRole('button',{name:'Cancel'})).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(deleteDialog).toHaveCount(0);
  await expect(deleteImport).toBeFocused();
  await deleteImport.click();
  await expect(deleteDialog).toBeVisible();
  await deleteDialog.getByRole('button',{name:'Delete file'}).click();
  await expandLibraryFilters(page);await libraryDialog.getByLabel('Exercise source').selectOption('Your imports');
  await expect(libraryDialog.getByText('No personal imports yet')).toBeVisible();
  await expect(libraryTrigger).toContainText('70');
  await libraryDialog.getByRole('button', { name: 'Close MIDI library' }).click();

  const chooserPromise = page.waitForEvent('filechooser');
  await libraryTrigger.click();
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await expect(libraryDialog).toBeVisible();
  const chooser = await chooserPromise;
  await chooser.setFiles({ name: 'broken.mid', mimeType: 'audio/midi', buffer: Buffer.from('not-midi') });
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.error-row')).toContainText(/malformed|truncated/i);
});

test('MIDI file picker and drop preflight use the parser size boundary before reading', async ({ page }) => {
  await page.addInitScript(() => {
    const read = File.prototype.arrayBuffer;
    (window as any).__midiFileReads = [];
    File.prototype.arrayBuffer = function () {
      (window as any).__midiFileReads.push(this.name);
      return read.call(this);
    };
  });
  await page.goto('/');
  await expect(page.locator('.score-note')).toHaveCount(32);
  const chooserPromise = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: /MIDI library/ }).click();
  await page.getByRole('dialog', { name: 'MIDI library' }).getByRole('button', { name: 'Import MIDI' }).click();
  await (await chooserPromise).setFiles({ name: 'large-picker.mid', mimeType: 'audio/midi', buffer: Buffer.alloc(8 * 1024 * 1024 + 1) });
  await expect(page.locator('.error-row')).toContainText('Files larger than 8 MB are not supported.');
  expect(await page.evaluate(() => (window as any).__midiFileReads)).toEqual([]);

  const dropFile = async (size: number, name: string) => page.locator('#score-card').evaluate((element, file) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File([new Uint8Array(file.size)], file.name, { type: 'audio/midi' }));
    element.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: transfer }));
  }, { size, name });
  await dropFile(8 * 1024 * 1024, 'at-limit.mid');
  await expect(page.locator('.error-row')).toContainText(/malformed|truncated/i);
  expect(await page.evaluate(() => (window as any).__midiFileReads)).toEqual(['at-limit.mid']);
  await dropFile(8 * 1024 * 1024 + 1, 'large-drop.mid');
  await expect(page.locator('.error-row')).toContainText('Files larger than 8 MB are not supported.');
  expect(await page.evaluate(() => (window as any).__midiFileReads)).toEqual(['at-limit.mid']);
  await expect(page.locator('.score-note')).toHaveCount(32);
});

test('score popovers stay inside the viewport and footer controls remain compact', async ({ page }) => {
  for (const viewport of [{ width: 1280, height: 720 }, { width: 390, height: 844 }]) {
    await page.setViewportSize(viewport);
    await page.goto('/');

    await page.getByRole('button',{name:/MIDI library/}).click();
    const currentFile=page.getByLabel('Current file information');
    await expect(currentFile).toBeVisible();
    expect(await currentFile.evaluate(element => {
      const rect = element.getBoundingClientRect();
      return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
    })).toBe(true);
    await page.getByRole('button',{name:'Close MIDI library'}).click();

    await page.getByLabel('Select bars').click();
    await expect(page.locator('#bar-selection-popover')).toBeVisible();
    await page.getByLabel('Bar 2',{exact:true}).check();
    await page.getByLabel('Bar 3',{exact:true}).check();
    await expect(page.locator('#bar-selection-popover')).toBeVisible();
    await expect(page.locator('.score-measure-number.selected-bar-number')).toHaveCount(2);
    expect(await page.locator('#bar-selection-popover').evaluate(element => {
      const rect = element.getBoundingClientRect();
      return rect.left >= 0 && rect.right <= window.innerWidth && rect.top >= 0 && rect.bottom <= window.innerHeight;
    })).toBe(true);
    await expect(page.locator('.practice-toolbar')).toHaveCount(0);
    await expect(page.locator('.mode-segment')).toHaveCount(0);

    await page.getByLabel('Close bar selection').click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.keyboard.press('Escape');
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.locator('#notation').click({ position: { x: 12, y: 12 } });
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.getByLabel('Select bars').click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByLabel('Select bars').click();
    await page.getByRole('button', { name: 'Open settings' }).click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.getByRole('button', { name: 'Close settings' }).first().click();
    await page.getByLabel('Select bars').click();
    await page.getByRole('button', { name: 'All bars' }).click();
    await page.getByLabel('Close bar selection').click();
    await expect(page.locator('.start-button')).toContainText('Start performance');
  }
});

test('metronome and bar popovers share dismissal and persisted settings', async ({ page }) => {
  for (const viewport of [{ width: 1280, height: 720 }, { width: 320, height: 568 }, { width: 844, height: 390 }]) {
    await page.setViewportSize(viewport);
    await page.goto('/');
    const trigger = page.locator('#visual-metronome');
    const popup = page.locator('#metronome-popover');
    await trigger.click();
    await expect(trigger).toHaveAttribute('aria-expanded', 'true');
    await expect(popup).toBeVisible();
    expect(await popup.evaluate(element => ({
      overflow: element.scrollHeight - element.clientHeight,
      horizontalOverflow: element.scrollWidth - element.clientWidth,
    }))).toEqual({ overflow: 0, horizontalOverflow: 0 });
    for (const control of ['Tempo in BPM', 'Count-in', 'Subdivision', 'Click timbre', 'Metronome volume']) {
      expect(await popup.getByLabel(control).evaluate(element => {
        const bounds = element.getBoundingClientRect();
        const panel = element.closest('#metronome-popover')!.getBoundingClientRect();
        return bounds.top >= panel.top && bounds.bottom <= panel.bottom && bounds.left >= panel.left && bounds.right <= panel.right;
      }), `${control} is clipped at ${viewport.width}x${viewport.height}`).toBe(true);
    }
    const bounds = await popup.evaluate(element => {
      const rect = element.getBoundingClientRect();
      return { left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom };
    });
    expect(bounds.left, JSON.stringify({ viewport, bounds })).toBeGreaterThanOrEqual(0);
    expect(bounds.right, JSON.stringify({ viewport, bounds })).toBeLessThanOrEqual(viewport.width);
    expect(bounds.top, JSON.stringify({ viewport, bounds })).toBeGreaterThanOrEqual(0);
    expect(bounds.bottom, JSON.stringify({ viewport, bounds })).toBeLessThanOrEqual(viewport.height);
    await popup.getByLabel('Tempo in BPM').fill('136');
    await popup.getByLabel('Count-in').selectOption('2');
    await popup.getByLabel('Subdivision').selectOption('2');
    await popup.getByLabel('Click timbre').selectOption('cowbell');
    await expect(popup).toBeVisible();
    await page.getByLabel('Select bars').click();
    await expect(popup).toBeHidden();
    await expect(page.locator('#bar-selection-popover')).toBeVisible();
    await trigger.click();
    await expect(page.locator('#bar-selection-popover')).toBeHidden();
    await page.keyboard.press('Escape');
    await expect(popup).toBeHidden();
    await expect(trigger).toBeFocused();
    await trigger.click();
    await trigger.click();
    await expect(popup).toBeHidden();
    await trigger.click();
    await expect(popup).toBeVisible();
    await expect(popup.getByLabel('Tempo in BPM')).toHaveValue('136');
    await expect(popup.getByLabel('Count-in')).toHaveValue('2');
    await expect(popup.getByLabel('Subdivision')).toHaveValue('2');
    await expect(popup.getByLabel('Click timbre')).toHaveValue('cowbell');
    await popup.getByLabel('Tempo in BPM').fill('147');
    await popup.getByLabel('Count-in').selectOption('0');
    await popup.getByLabel('Subdivision').selectOption('4');
    await popup.getByLabel('Click timbre').selectOption('crisp');
    await page.getByLabel('Close metronome settings').click();
    await trigger.click();
    await expect(popup.getByLabel('Tempo in BPM')).toHaveValue('147');
    await expect(popup.getByLabel('Count-in')).toHaveValue('0');
    await expect(popup.getByLabel('Subdivision')).toHaveValue('4');
    await expect(popup.getByLabel('Click timbre')).toHaveValue('crisp');
    await page.getByLabel('Close metronome settings').click();
    await expect(trigger).toBeFocused();
    await page.getByRole('button', { name: /MIDI library/ }).click();
    await expect(page.getByRole('dialog', { name: 'MIDI library' })).toBeVisible();
    await expect(popup).toBeHidden();
    await page.getByRole('button', { name: 'Close MIDI library' }).click();
    await expect(page.getByRole('button', { name: /MIDI library/ })).toBeFocused();
    await expect.poll(() => page.evaluate(() => new Promise<number | undefined>((resolve, reject) => {
      const request = indexedDB.open('rudiment');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => {
        const get = request.result.transaction('settings').objectStore('settings').get('app');
        get.onerror = () => reject(get.error);
        get.onsuccess = () => resolve(get.result?.value?.bpm);
      };
    }))).toBe(147);
    await page.reload();
    await trigger.click();
    await expect(popup.getByLabel('Tempo in BPM')).toHaveValue('147');
    await expect(popup.getByLabel('Count-in')).toHaveValue('0');
    await expect(popup.getByLabel('Subdivision')).toHaveValue('4');
    await expect(popup.getByLabel('Click timbre')).toHaveValue('crisp');
  }
});

test('metronome controls remain visible without scrolling at 200% zoom', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto('/');
  await page.evaluate(() => { document.documentElement.style.zoom = '200%'; });
  await page.locator('#visual-metronome').click();
  const popup = page.locator('#metronome-popover');
  await expect.poll(() => popup.evaluate(element => element.getBoundingClientRect().bottom)).toBeLessThanOrEqual(720);
  const geometry = await popup.evaluate(element => {
    const rect = element.getBoundingClientRect();
    return {
      left: rect.left, right: rect.right, top: rect.top, bottom: rect.bottom,
      overflow: element.scrollHeight - element.clientHeight,
      horizontalOverflow: element.scrollWidth - element.clientWidth,
    };
  });
  expect(geometry.left).toBeGreaterThanOrEqual(0);
  expect(geometry.right).toBeLessThanOrEqual(1280);
  expect(geometry.top).toBeGreaterThanOrEqual(0);
  expect(geometry.bottom).toBeLessThanOrEqual(720);
  expect(geometry.overflow).toBe(0);
  expect(geometry.horizontalOverflow).toBe(0);
  for (const control of ['Tempo in BPM', 'Count-in', 'Subdivision', 'Click timbre', 'Metronome volume']) {
    await expect(popup.getByLabel(control)).toBeInViewport();
  }
});

test('metronome preview errors remain visible without scrolling', async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 568 });
  await page.route('**/audio/cowbell-accent.wav', route => route.abort());
  await page.goto('/');
  await page.locator('#visual-metronome').click();
  const popup = page.locator('#metronome-popover');
  await popup.getByLabel('Click timbre').selectOption('cowbell');
  await popup.getByRole('button', { name: 'Preview' }).click();
  await expect(popup.locator('.metronome-preview-error')).toContainText('Metronome preview failed');
  await expect.poll(() => popup.evaluate(element => {
    const rect = element.getBoundingClientRect();
    return rect.top >= 0 && rect.bottom <= innerHeight && element.scrollHeight === element.clientHeight;
  })).toBe(true);
});

test('a large personal MIDI library scrolls in one list without pagination', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(async () => {
    const bytes = Array.from(new Uint8Array(await (await fetch('public/exercises/quarter-note-reference.mid')).arrayBuffer()));
    const database = await new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open('rudiment');
      request.onerror = () => reject(request.error);
      request.onsuccess = () => resolve(request.result);
    });
    await new Promise<void>((resolve, reject) => {
      const transaction = database.transaction('imports', 'readwrite');
      const store = transaction.objectStore('imports');
      for (let index = 1; index <= 13; index += 1) {
        store.put({hash:`pagination-${index}`,name:`Exercise ${String(index).padStart(2,'0')}.mid`,bytes});
      }
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(transaction.error);
    });
    database.close();
  });
  await page.reload();
  await page.getByRole('button', { name: /MIDI library/ }).click();
  const dialog = page.getByRole('dialog', { name: 'MIDI library' });
  await expandLibraryFilters(page);await dialog.getByLabel('Exercise source').selectOption('Your imports');
  // Every import renders in the single scrolling list; page controls are gone.
  await expect(dialog.locator('.personal-library-card')).toHaveCount(13);
  await expect(dialog.getByText(/Page \d+ of/)).toHaveCount(0);
  const list = dialog.locator('.library-page');
  await expect(list).toContainText('Exercise 13.mid');
  await expect.poll(() => list.evaluate((element) => element.scrollHeight > element.clientHeight || element.scrollHeight >= element.clientHeight)).toBe(true);
});

test('restoring the last MIDI exercise preserves the saved practice tempo', async ({ page }) => {
  await page.goto('/');
  const chooserPromise = page.waitForEvent('filechooser');
  await page.getByRole('button', { name: /MIDI library/ }).click();
  const libraryDialog = page.getByRole('dialog', { name: 'MIDI library' });
  await libraryDialog.getByRole('button', { name: 'Import MIDI' }).click();
  await expect(libraryDialog).toBeVisible();
  await (await chooserPromise).setFiles('web/public/exercises/quarter-note-reference.mid');
  await expect(libraryDialog).toHaveCount(0);
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await setTempo(page, '137');
  await expect.poll(() => page.evaluate(() => new Promise<number | undefined>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const get = request.result.transaction('settings').objectStore('settings').get('app');
      get.onerror = () => reject(get.error);
      get.onsuccess = () => resolve(get.result?.value?.bpm);
    };
  }))).toBe(137);
  await page.reload();
  await expect(page.locator('.score-note[data-written-duration="q"]')).toHaveCount(8);
  await expect(page.locator('#metronome-popover').getByLabel('Tempo in BPM')).toHaveValue('137');
});

test('simulated Web MIDI preserves message details and filters non-attacks', async ({ page }) => {
  await page.addInitScript(() => {
    const input = {
      id: 'fake-kit-1', name: 'Acceptance Kit', manufacturer: 'Rudiment Test', type: 'input',
      state: 'connected', connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void), onstatechange: null as null | ((event: unknown) => void),
      open: async () => input, close: async () => input,
      addEventListener: () => {},
      removeEventListener: () => {},
      dispatch: (data: number[], timestamp = performance.now()) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: timestamp }),
    };
    const stateListeners: Array<(event: unknown) => void> = [];
    const access = {
      inputs: new Map([[input.id, input]]), outputs: new Map(), sysexEnabled: false,
      onstatechange: null as null | ((event: unknown) => void),
      addEventListener: (type: string, callback: (event: unknown) => void) => { if (type === 'statechange') stateListeners.push(callback); },
      removeEventListener: () => {},
      disconnect: () => { access.inputs.delete(input.id); input.state = 'disconnected'; input.connection = 'pending'; const event = { port: input, timeStamp: performance.now() }; access.onstatechange?.(event); stateListeners.forEach(callback => callback(event)); },
      reconnect: () => { access.inputs.set(input.id,input); input.state = 'connected'; input.connection = 'open'; const event = { port: input, timeStamp: performance.now() }; access.onstatechange?.(event); stateListeners.forEach(callback => callback(event)); },
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', { configurable: true, value: { query: async () => ({ state: 'prompt', onchange: null }) } });
    Object.assign(window, { __rudimentFakeInput: input, __rudimentFakeAccess: access });
  });
  await page.goto('/');
  const audioDiagnostics = () => page.evaluate(() =>
    (window as unknown as { rudiment: { audioDiagnostics(): { contextState: string; sampleLayers: number; snareStarts: number } } }).rudiment.audioDiagnostics()
  );
  await expect(page.locator('#onboarding .midi-state')).toContainText('Acceptance Kit · connected');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByRole('button', { name: 'Retry connection' }).click();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect.poll(async () => (await audioDiagnostics()).contextState).toBe('running');
  await expect.poll(async () => (await audioDiagnostics()).sampleLayers).toBe(4);
  await page.getByRole('button', { name: 'Stats' }).click();
  await page.evaluate(() => (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99, 38, 100]));
  await expect(page.getByRole('dialog', { name: 'Practice statistics' })).toHaveCount(0);
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByText('MIDI diagnostics').click();
  const startsBeforeLow = (await audioDiagnostics()).snareStarts;
  await page.evaluate(() => {
    const input = (window as unknown as { __rudimentFakeInput: { dispatch(data: number[],timestamp?:number): void } }).__rudimentFakeInput;
    input.dispatch([0x99, 38, 1],1234.567);
  });
  await expect(page.locator('#onboarding .diagnostics')).toContainText('1234.567 ms');
  await expect(page.locator('#onboarding .diagnostics')).toContainText('velocity 1');
  await expect.poll(async () => (await audioDiagnostics()).snareStarts).toBe(startsBeforeLow + 1);
  const startsAfterLow = startsBeforeLow + 1;
  await page.evaluate(() => {
    const input = (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput;
    input.dispatch([0x99, 38, 0]);
    input.dispatch([0xb9, 4, 90]);
  });
  await page.waitForTimeout(60);
  expect((await audioDiagnostics()).snareStarts).toBe(startsAfterLow);
  await page.evaluate(() => (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99,38,100]));
  await expect(page.locator('#onboarding .diagnostics')).toContainText('note_on');
  await expect(page.locator('#onboarding .diagnostics')).toContainText('note_off');
  await expect(page.locator('#onboarding .diagnostics')).toContainText('cc');
  await expect(page.locator('#onboarding .diagnostics')).toContainText(/153,\s*38,\s*100/);
  await expect(page.locator('.live-assessment')).toHaveCount(0);
  // Cancelling MIDI Learn must disarm it: the next ordinary hit cannot
  // silently rewrite the pad mapping (issue 310).
  await page.getByRole('button', { name: 'Learn snare' }).click();
  await expect(page.locator('#onboarding').getByText('Hit your snare now…')).toBeVisible();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await page.evaluate(() => (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99, 40, 112]));
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(page.locator('#onboarding').getByText('snare · note 40, channel 10')).toHaveCount(0);
  await expect(page.locator('#onboarding').getByText('Quick MIDI Learn')).toBeVisible();
  await page.getByRole('button', { name: 'Learn snare' }).click();
  await page.evaluate(() => (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99, 40, 112]));
  await expect(page.locator('#onboarding').getByText('snare · note 40, channel 10')).toBeVisible();
  await page.getByRole('button', { name: 'Learn kick' }).click();
  await page.evaluate(() => (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99, 60, 108]));
  await expect(page.locator('#onboarding').getByText('kick · note 60, channel 10')).toBeVisible();
  await page.getByRole('button', { name: 'Learn open hi-hat' }).click();
  await page.evaluate(() => (window as unknown as { __rudimentFakeInput: { dispatch(data: number[]): void } }).__rudimentFakeInput.dispatch([0x99, 61, 106]));
  await expect(page.locator('#onboarding').getByText('open hi-hat · note 61, channel 10')).toBeVisible();
  await page.waitForTimeout(400);
  await page.evaluate(() => (window as unknown as { __rudimentFakeAccess: { disconnect(): void } }).__rudimentFakeAccess.disconnect());
  await expect(page.locator('#onboarding .midi-state')).toContainText('Drums disconnected');
  await page.evaluate(() => (window as unknown as { __rudimentFakeAccess: { reconnect(): void } }).__rudimentFakeAccess.reconnect());
  await expect(page.locator('#onboarding .midi-state')).toContainText('Acceptance Kit · connected');
  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(page.locator('#onboarding').getByText('snare · note 40, channel 10')).toBeVisible();
  await expect(page.locator('#onboarding').getByText('kick · note 60, channel 10')).toBeVisible();
  await expect(page.locator('#onboarding').getByText('open hi-hat · note 61, channel 10')).toBeVisible();
});

test('MIDI monitoring does not generate a substitute snare when sample decoding stalls', async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(BaseAudioContext.prototype,'decodeAudioData',{
      configurable:true,
      value:() => new Promise<AudioBuffer>(() => {})
    });
    const input = {
      id:'midiweb-kit',name:'MIDIWeb Kit',manufacturer:'Rudiment Test',type:'input',
      state:'connected',connection:'open',onmidimessage:null as null | ((event:unknown)=>void),onstatechange:null,
      open:async()=>input,close:async()=>input,addEventListener:()=>{},removeEventListener:()=>{},
      dispatch:(data:number[])=>input.onmidimessage?.({data:new Uint8Array(data),timeStamp:performance.now()})
    };
    const access={inputs:new Map([[input.id,input]]),outputs:new Map(),sysexEnabled:false,onstatechange:null,addEventListener:()=>{},removeEventListener:()=>{}};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.assign(window,{__rudimentMidiWebInput:input});
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('MIDIWeb Kit · connected');
  await page.getByRole('button',{name:'Open settings'}).click();
  await page.getByRole('button',{name:'Open MIDI connection setup'}).click();
  await page.locator('#onboarding').getByRole('button',{name:'Retry connection'}).click();
  await page.getByRole('button',{name:'Enter practice workspace'}).click();
  await page.evaluate(()=>(window as unknown as {__rudimentMidiWebInput:{dispatch(data:number[]):void}}).__rudimentMidiWebInput.dispatch([0x99,38,96]));
  await page.waitForTimeout(100);
  const diagnostics=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics());
  expect(diagnostics.contextState).toBe('running');
  expect(diagnostics.sampleLayers).toBe(0);
  expect(diagnostics.snareGain).toBeGreaterThan(0);
  expect(diagnostics.snareStarts).toBe(0);
  expect(diagnostics.activeVoices).toBe(0);
  expect(diagnostics.scheduledVoices).toBe(0);
  expect(diagnostics.lastSnareError).toBeNull();
});

test('multiple MIDI inputs remain silent until one device is selected', async ({ page }) => {
  await page.addInitScript(() => {
    const makeInput = (id: string, name: string) => {
      const input = {
        id, name, manufacturer: 'Rudiment Test', type: 'input', state: 'connected', connection: 'open',
        onmidimessage: null as null | ((event: unknown) => void), onstatechange: null,
        open: async () => input, close: async () => input,
        addEventListener: () => {}, removeEventListener: () => {},
        dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
      };
      return input;
    };
    const first = makeInput('kit-a', 'Kit A'), second = makeInput('kit-b', 'Kit B');
    const access = { inputs: new Map([[first.id, first], [second.id, second]]), outputs: new Map(), sysexEnabled: false, onstatechange: null, addEventListener: () => {}, removeEventListener: () => {} };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.assign(window, { __rudimentMidiInputs: { first, second } });
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Choose a MIDI input');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByText('MIDI diagnostics').click();
  await page.evaluate(() => {
    const { first, second } = (window as any).__rudimentMidiInputs;
    first.dispatch([0x99, 38, 90]); second.dispatch([0x99, 38, 100]);
  });
  await expect(page.locator('#onboarding .diagnostics')).toContainText('No MIDI messages received yet.');
  await page.locator('#onboarding').getByLabel('Input device').selectOption('kit-b');
  await page.evaluate(() => {
    const { first, second } = (window as any).__rudimentMidiInputs;
    first.dispatch([0x99, 38, 91]); second.dispatch([0x99, 38, 101]);
  });
  await expect(page.locator('#onboarding .diagnostics')).toContainText('velocity 101');
  await expect(page.locator('#onboarding .diagnostics')).not.toContainText('velocity 91');
  // Changing the device in setup persists it, and setup returns to the normal
  // practice workspace instead of leaving a parallel configuration flow open.
  await expect.poll(() => page.evaluate(() => localStorage.getItem('rudiment-midi-input'))).toBe('kit-b');
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('main.app')).not.toHaveAttribute('inert', '');
  await expect(page.getByRole('button', { name: 'Open settings' })).toBeVisible();
});

test('previously authorised sole MIDI input reconnects automatically', async ({ page }) => {
  await page.addInitScript(() => {
    const input = { id:'returning-kit',name:'Returning Kit',manufacturer:'Test',type:'input',state:'connected',connection:'open',onmidimessage:null,onstatechange:null,open:async()=>input,close:async()=>input };
    const access={inputs:new Map([[input.id,input]]),outputs:new Map(),sysexEnabled:false,onstatechange:null};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    localStorage.setItem('rudiment-midi-input',input.id);
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Returning Kit · connected');
  await expect(page.locator('.mode-segment')).toHaveCount(0);
  await expect(page.getByLabel('Select bars')).toBeVisible();
});

test('last selected MIDI input reconnects automatically when several inputs are available', async ({ page }) => {
  await page.addInitScript(() => {
    const makeInput=(id:string,name:string)=>{
      const input={id,name,manufacturer:'Rudiment Test',type:'input',state:'connected',connection:'open',onmidimessage:null,onstatechange:null,open:async()=>input,close:async()=>input};
      return input;
    };
    const first=makeInput('kit-a','Kit A'),second=makeInput('kit-b','Kit B');
    const access={inputs:new Map([[first.id,first],[second.id,second]]),outputs:new Map(),sysexEnabled:false,onstatechange:null};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Choose a MIDI input');
  await page.getByRole('button',{name:'Open settings'}).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByLabel('Input device').selectOption('kit-b');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Kit B · connected');
  await page.reload();
  await expect(page.locator('#onboarding .midi-state')).toContainText('Kit B · connected');
  await page.getByRole('button',{name:'Open settings'}).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByLabel('Input device').selectOption('kit-a');
  await page.reload();
  await expect(page.locator('#onboarding .midi-state')).toContainText('Kit A · connected');
});

test('remembered MIDI input reconnects when the browser changes its port id', async ({ page }) => {
  await page.addInitScript(() => {
    const makeInput=(id:string,name:string,manufacturer:string)=>{
      const input={id,name,manufacturer,type:'input',state:'connected',connection:'open',onmidimessage:null,onstatechange:null,open:async()=>input,close:async()=>input};
      return input;
    };
    const remembered=makeInput('new-browser-id','Stage Drums','Acme'),other=makeInput('other-kit','Other Kit','Acme');
    const access={inputs:new Map([[remembered.id,remembered],[other.id,other]]),outputs:new Map(),sysexEnabled:false,onstatechange:null};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    localStorage.setItem('rudiment-midi-input','old-browser-id');
    localStorage.setItem('rudiment-midi-input-identity',JSON.stringify({name:'Stage Drums',manufacturer:'Acme'}));
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Stage Drums · connected');
  expect(await page.evaluate(()=>localStorage.getItem('rudiment-midi-input'))).toBe('new-browser-id');
});

test('auto-connect selects a sole MIDI input even when a different input was remembered', async ({ page }) => {
  await page.addInitScript(() => {
    const input={id:'other-kit',name:'Other Kit',manufacturer:'Acme',type:'input',state:'connected',connection:'open',onmidimessage:null,onstatechange:null,open:async()=>input,close:async()=>input};
    const access={inputs:new Map([[input.id,input]]),outputs:new Map(),sysexEnabled:false,onstatechange:null};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    localStorage.setItem('rudiment-midi-input','remembered-kit');
    localStorage.setItem('rudiment-midi-input-identity',JSON.stringify({name:'Stage Drums',manufacturer:'Acme'}));
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Other Kit · connected');
  expect(await page.evaluate(()=>localStorage.getItem('rudiment-midi-input'))).toBe('other-kit');
  await page.reload();
  await expect(page.locator('#onboarding .midi-state')).toContainText('Other Kit · connected');
});

test('multiple MIDI inputs wait for a selection when the remembered input is unavailable', async ({ page }) => {
  await page.addInitScript(() => {
    const makeInput=(id:string,name:string)=>{
      const input={id,name,manufacturer:'Acme',type:'input',state:'connected',connection:'open',onmidimessage:null,onstatechange:null,open:async()=>input,close:async()=>input};
      return input;
    };
    const first=makeInput('kit-a','Kit A'),second=makeInput('kit-b','Kit B');
    const access={inputs:new Map([[first.id,first],[second.id,second]]),outputs:new Map(),sysexEnabled:false,onstatechange:null};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    localStorage.setItem('rudiment-midi-input','remembered-kit');
    localStorage.setItem('rudiment-midi-input-identity',JSON.stringify({name:'Stage Drums',manufacturer:'Acme'}));
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('Choose a MIDI input');
  expect(await page.evaluate(()=>localStorage.getItem('rudiment-midi-input'))).toBe('remembered-kit');
});

test('a sole MIDI input plugged in after startup connects automatically', async ({ page }) => {
  await page.addInitScript(() => {
    const input={id:'late-kit',name:'Late Kit',manufacturer:'Test',type:'input',state:'disconnected',connection:'pending',onmidimessage:null,onstatechange:null,open:async()=>input,close:async()=>input};
    const access={inputs:new Map(),outputs:new Map(),sysexEnabled:false,onstatechange:null as null|((event:unknown)=>void),
      connect:()=>{
        input.state='connected';input.connection='open';access.inputs.set(input.id,input);
        access.onstatechange?.({port:input,timeStamp:performance.now()});
      }};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.assign(window,{__lateMidiAccess:access});
  });
  await page.goto('/');
  await expect(page.locator('#onboarding .midi-state')).toContainText('No MIDI drums detected');
  await page.evaluate(()=>(window as any).__lateMidiAccess.connect());
  await expect(page.locator('#onboarding .midi-state')).toContainText('Late Kit · connected');
});

test('MIDI hotplug selects the remaining input and pauses only when the selected input disconnects', async ({ page }) => {
  await page.addInitScript(() => {
    const makeInput=(id:string,name:string)=>{
      const input={id,name,manufacturer:'Test',type:'input',state:'connected',connection:'open',onmidimessage:null as null|((event:unknown)=>void),onstatechange:null,open:async()=>input,close:async()=>input,
        dispatch:(data:number[])=>input.onmidimessage?.({data:new Uint8Array(data),timeStamp:performance.now()})};
      return input;
    };
    const first=makeInput('kit-a','Kit A'),second=makeInput('kit-b','Kit B');
    const listeners:Array<(event:unknown)=>void>=[];
    const access={inputs:new Map([[first.id,first],[second.id,second]]),outputs:new Map(),sysexEnabled:false,onstatechange:null as null|((event:unknown)=>void),
      addEventListener:(type:string,callback:(event:unknown)=>void)=>{if(type==='statechange')listeners.push(callback);},removeEventListener:()=>{},
      change:(input:typeof first,connected:boolean)=>{
        input.state=connected?'connected':'disconnected';input.connection=connected?'open':'pending';
        if(connected)access.inputs.set(input.id,input);else access.inputs.delete(input.id);
        const event={port:input,timeStamp:performance.now()};access.onstatechange?.(event);listeners.forEach(callback=>callback(event));
      }};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    Object.assign(window,{__hotplug:{first,second,access}});
  });
  await page.goto('/');
  await page.getByRole('button',{name:'Open settings'}).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByLabel('Input device').selectOption('kit-b');
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await page.getByRole('button',{name:/Start practice/}).click();
  await expect(page.getByRole('button',{name:'Pause'})).toBeVisible();
  await page.evaluate(()=>{const {first,access}=(window as any).__hotplug;access.change(first,false);});
  await expect(page.locator('#onboarding .midi-state')).toContainText('Kit B · connected');
  await expect(page.getByRole('button',{name:'Pause'})).toBeVisible();
  await page.evaluate(()=>{const {first,access}=(window as any).__hotplug;access.change(first,true);});
  await expect(page.locator('#onboarding .midi-state')).toContainText('Kit B · connected');
  await page.evaluate(()=>{const {second,access}=(window as any).__hotplug;access.change(second,false);});
  await expect(page.locator('#onboarding .midi-state')).toContainText('Kit A · connected');
  await expect(page.getByRole('button',{name:'Resume'})).toBeVisible();
  expect(await page.evaluate(()=>localStorage.getItem('rudiment-midi-input'))).toBe('kit-a');
  await page.getByRole('button',{name:'Open settings'}).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await page.locator('#onboarding').getByText('MIDI diagnostics').click();
  await page.evaluate(()=>{const {first,second}=(window as any).__hotplug;first.dispatch([0x99,38,77]);second.dispatch([0x99,38,88]);});
  await expect(page.locator('#onboarding .diagnostics')).toContainText('velocity 77');
  await expect(page.locator('#onboarding .diagnostics')).not.toContainText('velocity 88');
});

test('past unplayed notes become missed while future notes stay neutral and the playhead interpolates continuously', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  // The hidden #playhead line's data-x/x1 mirror only while the opt-in
  // perfCounters channel is enabled; normal playback writes nothing to it.
  // Enable before starting so the visibility class toggle is not skipped.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.getByRole('button',{name:/Start practice/}).click();
  // SVG lines have a zero-width bounding box, so Playwright correctly reports
  // no box even while the stroked playhead is visibly rendered. The visible
  // playhead is the composited overlay; the SVG line mirrors attributes only.
  await expect(page.locator('#playhead')).toHaveClass(/visible/);
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect(page.locator('#playhead')).toHaveCSS('visibility','hidden');
  const first=Number(await page.locator('#playhead').getAttribute('data-x'));
  await expect.poll(async()=>Number(await page.locator('#playhead').getAttribute('data-x')),{timeout:1500}).toBeGreaterThan(first);
  expect(Number(await page.locator('#playhead').getAttribute('x1'))).toBeGreaterThan(0);
  expect(await page.locator('#notation').evaluate(element=>getComputedStyle(element).scrollBehavior)).toBe('auto');
  expect(await page.locator('#notation').evaluate(element=>getComputedStyle(element).scrollbarWidth)).toBe('none');
  expect(await page.locator('#notation').evaluate(element=>getComputedStyle(element,'::-webkit-scrollbar').display)).toBe('none');
  await page.waitForTimeout(350);
  // Tie the judged states to the playhead instead of only counting them: a
  // missed note must be behind the playhead and a neutral note ahead of it, so
  // a projection that froze or ran ahead cannot satisfy both.
  const noteState=await page.evaluate(()=>{
    const playheadBeat=Number(document.querySelector('#playhead')?.getAttribute('data-beat'));
    return {playheadBeat,notes:Array.from(document.querySelectorAll<SVGElement>('.score-note')).map(note=>({beat:Number(note.dataset.beat),judgement:note.dataset.judgement??null}))};
  });
  const missedNotes=noteState.notes.filter(note=>note.judgement==='missed');
  const pendingNotes=noteState.notes.filter(note=>note.judgement===null);
  expect(missedNotes.length).toBeGreaterThan(0);
  expect(missedNotes.length).toBeLessThan(noteState.notes.length);
  expect(missedNotes.every(note=>note.beat<noteState.playheadBeat)).toBe(true);
  expect(pendingNotes.some(note=>note.beat>noteState.playheadBeat)).toBe(true);
  expect(await page.locator('#notation').evaluate(element=>element.scrollLeft)).toBe(0);
  // Sample the diagnostic mirror over consecutive animation frames. These
  // assertions describe the projected positions, not how quickly the runner
  // services frames: the musical position always advances, x advances within a
  // bar, and pixels-per-beat stays constant there, so a frozen, rewinding or
  // snapped projection is rejected while a slow runner is not. Frame pacing
  // itself is measured by the performance suite.
  const motion=await page.evaluate(()=>new Promise<Array<{x:number,beat:number,bar:number}>>(resolve=>{
    const samples:Array<{x:number,beat:number,bar:number}>=[];
    const line=document.querySelector('#playhead');
    const tick=()=>{
      samples.push({x:Number(line?.getAttribute('data-x')),beat:Number(line?.getAttribute('data-beat')),bar:Number(line?.getAttribute('data-bar'))});
      if(samples.length<16)requestAnimationFrame(tick);else resolve(samples);
    };
    requestAnimationFrame(tick);
  }));
  const projectionFault=(samples:typeof motion)=>{
    // A loaded runner can service two sampling frames between playhead
    // commits, repeating the position; that is pacing, not a projection
    // fault. Drop consecutive repeats before judging the sequence itself.
    const distinct=samples.filter((sample,index)=>index===0||sample.beat!==samples[index-1].beat||sample.x!==samples[index-1].x);
    const steps=distinct.slice(1).map((sample,index)=>({beat:sample.beat-distinct[index].beat,x:sample.x-distinct[index].x,bar:distinct[index].bar,sameBar:sample.bar===distinct[index].bar}));
    // The musical position always advances; x advances within a bar. A system
    // row wrap legitimately restarts x at the left margin of the next row.
    if(steps.length<3||steps.some(step=>!(step.beat>0))||steps.some(step=>step.sameBar&&!(step.x>0)))return true;
    // Pixels-per-beat is a property of each bar's layout, so compare slopes
    // within a bar. Bars can have different widths, and a sampling window that
    // crosses a bar boundary must not look like a projection fault.
    const slopesByBar=new Map<number,number[]>();
    for(const step of steps)if(step.sameBar){const slopes=slopesByBar.get(step.bar)??[];slopes.push(step.x/step.beat);slopesByBar.set(step.bar,slopes);}
    const groups=[...slopesByBar.values()].filter(slopes=>slopes.length>=2);
    return groups.length===0||groups.some(slopes=>{const mean=slopes.reduce((sum,value)=>sum+value,0)/slopes.length;return !Number.isFinite(mean)||slopes.some(slope=>Math.abs(slope-mean)>mean*.05);});
  };
  expect(projectionFault(motion)).toBe(false);
  // The same predicate rejects a projection whose x stops following the
  // musical position, so the check above is discriminating rather than vacuous.
  const midpoint=motion[Math.floor(motion.length/2)];
  expect(projectionFault(motion.map((sample,index)=>index>=motion.length/2?{...sample,x:midpoint.x}:sample))).toBe(true);
  await page.getByRole('button',{name:/Pause/}).click();
  await expect(page.getByRole('button',{name:/Resume/})).toBeVisible();
  const samplePlayhead=()=>page.evaluate(()=>new Promise<Array<{x:number,row:number,beat:number}>>(resolve=>{
    const values:Array<{x:number,row:number,beat:number}>=[];
    const line=document.querySelector('#playhead');
    const tick=()=>{
      values.push({x:Number(line?.getAttribute('data-x')),row:Number(line?.getAttribute('data-row')),beat:Number(line?.getAttribute('data-beat'))});
      if(values.length<8)requestAnimationFrame(tick);else resolve(values);
    };
    requestAnimationFrame(tick);
  }));
  const pausedSamples=await samplePlayhead();
  // While paused every sampled frame must report the same position.
  expect(new Set(pausedSamples.map(sample=>JSON.stringify(sample))).size,JSON.stringify(pausedSamples)).toBe(1);
  const paused=pausedSamples[0];
  await page.getByRole('button',{name:/Resume/}).click();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  const resumed=await samplePlayhead();
  // x restarts at the left margin when the system row wraps, so judge x only
  // within a row; the musical position spans rows and must keep advancing.
  expect(resumed.slice(1).every((sample,index)=>sample.row!==resumed[index].row||sample.x>=resumed[index].x),JSON.stringify({paused,resumed})).toBe(true);
  const resumedBeats=resumed.map(sample=>sample.beat);
  // A loop restart is the only legitimate backward step; it is a whole-loop
  // jump, not the fractional re-anchor a resume may do.
  const loopRestart=resumedBeats.some((beat,index)=>index>0&&beat<resumedBeats[index-1]-1);
  expect(resumedBeats.slice(1).every((beat,index)=>beat>=resumedBeats[index])||loopRestart,JSON.stringify({paused,resumed})).toBe(true);
  expect(new Set(resumed.map(sample=>`${sample.row}:${sample.x}`)).size,JSON.stringify(resumed)).toBeGreaterThan(1);
  if(!loopRestart)expect(resumedBeats.at(-1),JSON.stringify({paused,resumed})).toBeGreaterThan(paused.beat);
  await expect(page.locator('#playhead')).toHaveClass(/visible/);
});

test('opt-in playhead diagnostic compares wall-clock motion and follows pause, resume, and restart',async({page})=>{
  await page.goto('/?playhead-debug=1');
  await setTempo(page,'80');
  await page.getByRole('button',{name:'Open settings'}).click();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:/Start practice/}).click();

  const reference=page.locator('.playhead-reference-overlay');
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect(reference).toHaveClass(/visible/);
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.playheadDebugSnapshot().frames.length)).toBeGreaterThan(8);
  const samples=await page.evaluate(()=>(window as any).rudiment.playheadDebugSnapshot().frames.filter((frame:any)=>Number.isFinite(frame.green_x)&&Number.isFinite(frame.blue_x)));
  expect(samples.length).toBeGreaterThan(4);
  expect(samples.at(-1).blue_x).toBeGreaterThan(samples[0].blue_x);
  expect(await page.locator('#notation').evaluate(element=>element.scrollTop)).toBe(0);

  await page.getByRole('button',{name:'Pause'}).click();
  const paused=await reference.getAttribute('data-x');
  const pausedFrames=await page.evaluate(()=>(window as any).rudiment.playheadDebugSnapshot().frames.length);
  await page.waitForTimeout(150);
  expect(await reference.getAttribute('data-x')).toBe(paused);
  expect(await page.evaluate(()=>(window as any).rudiment.playheadDebugSnapshot().frames.length)).toBe(pausedFrames);

  await page.getByRole('button',{name:'Resume'}).click();
  await expect.poll(()=>reference.getAttribute('data-x')).not.toBe(paused);
  const csv=await page.evaluate(()=>(window as any).rudiment.playheadDebugCsv());
  expect(csv).toContain('frame_interval_ms,green_x,blue_x,green_increment,blue_increment');

  await page.getByRole('button',{name:/Restart/}).click();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect(reference).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeLessThan(2);
  await page.getByRole('button',{name:/Pause/}).click();
});

test('settings diagnostics toggle the reference overlay at runtime and reset restores defaults',async({page})=>{
  await page.goto('/');
  await page.getByRole('button',{name:'Open settings'}).click();
  await expandDiagnostics(page);
  await expect(page.locator('#diagnostics-settings')).toContainText(/Bridge build: \d{8}-\d+/);
  const overlayToggle=page.getByLabel('Reference playhead overlay');
  await expect(overlayToggle).not.toBeChecked();
  await overlayToggle.check();
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Close settings'}).first().click();

  await page.getByRole('button',{name:/Start practice/}).click();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect(page.locator('.playhead-reference-overlay')).toHaveClass(/visible/);
  await expect(page.locator('.playhead-debug-hud')).toContainText(/rAF p95 .*p99 .* ms.*>18\.5 ms: \d+.*tick p95 .* ms/);
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.playheadDebugSnapshot().frames.length)).toBeGreaterThan(8);
  const hud=await page.evaluate(()=>(window as any).rudiment.playheadHudSnapshot());
  expect(hud.build).toMatch(/^\d{8}-\d+$/);
  expect(hud.frame_n).toBeGreaterThan(4);
  expect(Number.isFinite(hud.frame_p99)).toBe(true);

  // Opening settings pauses practice; switching the diagnostic off mid-session
  // must remove the reference without disturbing the transport.
  await page.getByRole('button',{name:'Open settings'}).click();
  await expandDiagnostics(page);
  await overlayToggle.uncheck();
  await expect(page.locator('.playhead-reference-overlay')).not.toHaveClass(/visible/);
  await expect(page.locator('.playhead-debug-hud')).toHaveCount(0);
  // Counters-only measurement mode: the HUD must be readable without the
  // reference overlay's own visual overhead.
  await page.getByLabel('Performance counters').check();
  await expect(page.locator('.playhead-debug-hud')).toHaveCount(1);
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:'Resume'}).click();
  await page.waitForTimeout(250);
  expect(await page.locator('.playhead-reference-overlay').getAttribute('class')).not.toContain('visible');
  expect(await page.locator('#playhead')).toHaveClass(/visible/);

  // Beat-judder bisection sub-toggles: pulse animations cancel at runtime
  // and are not re-armed while disabled.
  await page.getByRole('button',{name:'Open settings'}).click();
  await expandDiagnostics(page);
  await page.getByLabel('Metronome beat pulses').uncheck();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.getByRole('button',{name:'Resume'}).click();
  await page.waitForTimeout(400);
  // Only the pulse channel's own animations (the dot's pulse and its glow)
  // must be gone and stay un-re-armed while disabled. The master beat-lights
  // channel is still enabled here, so its pre-armed highlight transitions on
  // each dot's last element legitimately keep running and must not be counted.
  expect(await page.evaluate(()=>[...document.querySelectorAll('.visual-metronome-beats i')]
    .flatMap(dot=>[dot,...dot.querySelectorAll('.visual-metronome-glow')])
    .reduce((sum,el)=>sum+el.getAnimations().length,0))).toBe(0);

  await page.getByRole('button',{name:'Open settings'}).click();
  await expandDiagnostics(page);
  await page.getByRole('button',{name:'Reset diagnostics'}).click();
  await expect(overlayToggle).not.toBeChecked();
  await expect(page.getByLabel('Scoring and UI updates')).toBeChecked();
  await expect(page.getByLabel('Metronome beat lights')).toBeChecked();
  await expect(page.getByLabel('Performance counters')).not.toBeChecked();
  await expect(page.getByLabel('Metronome beat pulses')).toBeChecked();
  await expect(page.locator('.playhead-debug-hud')).toHaveCount(0);
  await page.getByRole('button',{name:'Close settings'}).first().click();
});

test('minimal playhead-only diagnostic keeps the transport moving, completes and skips saving',async({page})=>{
  await page.goto('/');
  await setTempo(page,'240');
  await page.getByRole('button',{name:'Open settings'}).click();
  await expandDiagnostics(page);
  await setCountIn(page, '0');
  await page.getByRole('button',{name:'Minimal playhead-only'}).click();
  await page.getByRole('button',{name:'Close settings'}).first().click();

  const sessionsBefore=await page.evaluate(async()=>(await (window as any).rudiment.loadSessions()).length);
  await page.getByRole('button',{name:/Start practice/}).click();
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  const first=await page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat);
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(first+1);

  // The scoring/UI tick is disabled, but the transport still completes on its
  // own schedule and the run must not be saved as a performance result.
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().activeRun),{timeout:30000}).toBe(false);
  await expect(page.locator('.playhead-overlay')).not.toHaveClass(/visible/);
  await expect(page.locator('.error-row')).toHaveClass(/hidden/);
  expect(await page.evaluate(async()=>(await (window as any).rudiment.loadSessions()).length)).toBe(sessionsBefore);

  // Resetting diagnostics restores normal saving.
  await page.getByRole('button',{name:'Open settings'}).click();
  await expandDiagnostics(page);
  await page.getByRole('button',{name:'Reset diagnostics'}).click();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await page.locator('.start-button').click();
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().activeRun),{timeout:30000}).toBe(false);
  expect(await page.evaluate(async()=>(await (window as any).rudiment.loadSessions()).length)).toBeGreaterThan(sessionsBefore);
});

test('playhead continues moving after entering bar two', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expandDiagnostics(page);
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.evaluate(() => {
    (window as any).__barTwoMotion = new Promise(resolve => {
      let sawBarTwo = false;
      let minimum = Number.POSITIVE_INFINITY;
      let maximum = Number.NEGATIVE_INFINITY;
      const sample = () => {
        const playhead = document.querySelector('#playhead');
        const bar = playhead?.getAttribute('data-bar');
        const x = Number(playhead?.getAttribute('x1'));
        if (bar === '1') {
          sawBarTwo = true;
          minimum = Math.min(minimum, x);
          maximum = Math.max(maximum, x);
        }
        if (sawBarTwo && bar !== '1') {
          resolve({ minimum, maximum });
          return;
        }
        requestAnimationFrame(sample);
      };
      requestAnimationFrame(sample);
    });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();

  const motion = await page.evaluate(() => (window as any).__barTwoMotion as Promise<{ minimum: number; maximum: number }>);
  expect(motion.maximum - motion.minimum).toBeGreaterThan(100);
  await expect(page.locator('#playhead')).not.toHaveAttribute('style', /transform/);
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('composited overlay is the visible playhead and reserves geometry writes for row changes',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=Array.from({length:16},(_,index)=>({beat:index*.5,notation_beat:index*.5,notation_duration_beats:.5,instrument:'snare',articulation:'center',note:38,hand:index%2===0?'R':'L',accent:false}));
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Overlay Test',meter_numerator:4,meter_denominator:4,hits});
  });
  const overlay=page.locator('.playhead-overlay');
  await expect(overlay).toHaveCount(1);
  await expect(page.locator('#playhead')).toHaveCSS('visibility','hidden');
  await expect(overlay).toHaveCSS('visibility','visible');
  await expect(overlay).toHaveCSS('will-change','transform');
  // The hidden #playhead line's data-x mirror only while the opt-in
  // perfCounters channel is enabled; normal playback writes nothing to it.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const result=await page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    const overlayElement=document.querySelector<HTMLElement>('.playhead-overlay')!;
    const line=document.querySelector('#playhead')!;
    const read=()=>({top:overlayElement.style.top,height:overlayElement.style.height,transform:overlayElement.style.transform});
    app.updateScore(.1,[]);const firstRow=read();
    app.updateScore(2.5,[]);const sameRow=read();
    // Read both writers in the same turn: the overlay transform and the
    // mirrored data-x come from the same authoritative position.
    const overlayX=Number(/translate3d\(([-\d.]+)px/.exec(overlayElement.style.transform)?.[1]);
    const lineX=Number(line.getAttribute('data-x'));
    app.updateScore(8.1,[]);const nextRow=read();
    return {firstRow,sameRow,nextRow,overlayX,lineX};
  });
  // Within one system the overlay moves only by transform; geometry writes
  // happen only at row boundaries so WebKit keeps the composited layer live.
  expect(result.sameRow.top).toBe(result.firstRow.top);
  expect(result.sameRow.height).toBe(result.firstRow.height);
  expect(result.sameRow.transform).not.toBe(result.firstRow.transform);
  expect(result.nextRow.top).not.toBe(result.firstRow.top);
  expect(result.overlayX).toBeCloseTo(result.lineX,3);
});

test('count-in for a selected bar never traverses the preceding bar', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 4',{exact:true}).check();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '1');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect(page.getByLabel('Select bars')).toContainText('BAR 4 / 4');

  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.getByRole('button', { name: /Start practice/ }).click();
  // The count-in camera must present the selected bar before the first
  // playable beat. An engraved score that overflows the notation viewport
  // must be scrolled; one that fits already shows every bar, so the camera
  // has nothing to move and scrollTop legitimately stays 0.
  await expect.poll(() => page.locator('#notation').evaluate(element => {
    const view = element.getBoundingClientRect();
    const bar = element.querySelector('.score-bar-highlight[data-score-bar="3"]')?.getBoundingClientRect();
    if (!bar) return false;
    if (element.scrollHeight > element.clientHeight + 1) return element.scrollTop > 0 && bar.bottom <= view.bottom + 1;
    return bar.top >= view.top - 1 && bar.bottom <= view.bottom + 1;
  })).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(8.25);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBeLessThan(12);
  await expect(page.locator('#playhead')).not.toHaveClass(/visible/);

  await expect(page.locator('#playhead')).toHaveClass(/visible/, { timeout: 3_000 });
  await expect(page.locator('#playhead')).toHaveAttribute('data-bar', '3');
  await expect(page.getByText(/BAR 4 \/ 4/)).toBeVisible();
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('early first downbeat and later loop hits stay on the selected bar', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 2',{exact:true}).check();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '4');
  await page.getByRole('button', { name: /Start practice/ }).click();

  // Capture feedback in the page while its loop is still visible. A Playwright
  // round trip can otherwise miss it when the next loop clears the score.
  const feedback = await page.evaluate(async () => {
    const beat = () => (window as any).rudiment.audioDiagnostics().currentBeat as number;
    const nextFrame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    const strike = async (start: number, end: number, count: number, feedbackDeadline: number, needsMarker: boolean) => {
      while (beat() < start) await nextFrame();
      const hitBeat = beat();
      if (hitBeat >= end) throw new Error(`Missed strike window ${start}–${end}; beat was ${hitBeat}`);
      for (let index = 0; index < count; index++)
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
      let judgement: string | null = null, markerRow: string | null = null;
      while (beat() < feedbackDeadline) {
        await nextFrame();
        judgement = document.querySelector('.score-note[data-beat="4"]')?.getAttribute('data-judgement') ?? null;
        markerRow = document.querySelector('.unmatched-hit-marker')?.getAttribute('data-system-row') ?? null;
        if (judgement && (!needsMarker || markerRow)) break;
      }
      return {
        hitBeat, feedbackBeat: beat(), judgement, markerRow,
        wrongBarNotes: document.querySelectorAll('.score-note[data-score-bar="2"][data-judgement]').length,
      };
    };
    return [
      await strike(3.82, 4, 1, 7.9, false),
      await strike(8.02, 8.3, 6, 11.9, true),
      await strike(12.02, 12.3, 6, 15.9, true),
    ];
  });
  expect(feedback[0].judgement, JSON.stringify(feedback[0])).toMatch(/perfect|good|early/);
  for (const loop of feedback.slice(1)) {
    expect(loop.judgement, JSON.stringify(loop)).toMatch(/perfect|good|early|late/);
    expect(loop.markerRow, JSON.stringify(loop)).toBe('1');
    expect(loop.wrongBarNotes, JSON.stringify(loop)).toBe(0);
  }
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('score keeps one bar per system and follows playback vertically without horizontal scrolling',async({page})=>{
  await page.goto('/');
  // The hidden #playhead line mirrors its geometry attributes only while the
  // opt-in perfCounters channel is enabled; normal playback writes nothing.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  await page.evaluate(()=>{
    const hits=Array.from({length:64},(_,index)=>({beat:index*.5,notation_beat:index*.5,notation_duration_beats:.5,instrument:'snare',articulation:'center',note:38,hand:index%2===0?'R':'L',accent:false}));
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Multi-line Test',meter_numerator:4,meter_denominator:4,hits});
  });
  const score=page.locator('#notation'),svg=score.locator('svg');
  await expect(svg).toHaveAttribute('aria-label',/Multi-line Test percussion notation/);
  await expect(svg).toHaveAttribute('data-staff-bounds',/^\[/);
  await expect.poll(()=>svg.getAttribute('data-bars-per-line')).toBe('1');
  await expect(svg).toHaveAttribute('data-staff-lines','5');
  const desktopRows=await page.locator('.score-note').evaluateAll(notes=>new Set(notes.map(note=>note.getAttribute('data-system-row'))).size);
  expect(desktopRows).toBeGreaterThan(1);
  const playheadCoversStaves=await page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    const svg=document.querySelector<SVGSVGElement>('#notation svg')!,barsPerLine=Number(svg.dataset.barsPerLine),meter=4;
    const bounds=JSON.parse(svg.dataset.staffBounds!) as Array<{top:number;bottom:number}>;
    return bounds.map((staff,row)=>{
      app.updateScore(row*barsPerLine*meter+.1,[]);
      const line=document.querySelector('#playhead')!;
      return Number(line.getAttribute('y1'))<=staff.top&&Number(line.getAttribute('y2'))>=staff.bottom;
    });
  });
  expect(playheadCoversStaves.length).toBeGreaterThan(1);
  expect(playheadCoversStaves.every(Boolean)).toBe(true);
  const systemLayout=await page.evaluate(()=>{
    const center=(note:Element)=>{const bounds=(note.querySelector('.vf-notehead > text') as SVGGraphicsElement).getBBox();return bounds.x+bounds.width/2;};
    const firstBar=[...document.querySelectorAll('.score-note[data-score-bar="0"]')],secondBar=[...document.querySelectorAll('.score-note[data-score-bar="1"]')];
    const innerGaps=[...firstBar.slice(1).map((note,index)=>center(note)-center(firstBar[index])),...secondBar.slice(1).map((note,index)=>center(note)-center(secondBar[index]))];
    return {
      counts:JSON.parse(document.querySelector('#notation svg')?.getAttribute('data-system-bar-counts')||'[]'),
      firstStart:center(firstBar[0]),secondStart:center(secondBar[0]),
      gapSpread:Math.max(...innerGaps)-Math.min(...innerGaps),
    };
  });
  expect(systemLayout.counts.every((count:number)=>count===1)).toBe(true);
  expect(systemLayout.firstStart).toBeCloseTo(systemLayout.secondStart,1);
  expect(systemLayout.gapSpread).toBeLessThan(2);

  const cameraMotion=await page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    const notation=document.querySelector<HTMLElement>('#notation')!;
    const positions=[3.99,4,4.25,4.5,4.75,5].map(beat=>{app.updateScore(beat,[]);return notation.scrollTop;});
    app.updateScore(4.5,[]);
    const repeated=notation.scrollTop;
    return {positions,repeated};
  });
  expect(Math.abs(cameraMotion.positions[1]-cameraMotion.positions[0])).toBeLessThan(1);
  expect(cameraMotion.positions.slice(1).every((position,index,items)=>index===0||position>=items[index-1])).toBe(true);
  expect(cameraMotion.positions[2]).toBeGreaterThan(cameraMotion.positions[1]);
  expect(cameraMotion.positions[4]).toBeLessThan(cameraMotion.positions[5]);
  expect(cameraMotion.repeated).toBeCloseTo(cameraMotion.positions[3],5);

  const nextSystemTransition=await page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    app.updateScore(3.99,[]);const before=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    app.updateScore(4,[]);const after=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    return {before,after,row:document.querySelector('#playhead')?.getAttribute('data-row')};
  });
  expect(nextSystemTransition.row).toBe('1');
  expect(nextSystemTransition.after).toBeLessThan(nextSystemTransition.before);

  await page.setViewportSize({width:390,height:844});
  await expect.poll(()=>svg.getAttribute('data-bars-per-line')).toBe('1');
  await expect.poll(()=>score.evaluate(element=>element.querySelector('svg')?.getBoundingClientRect().width)).toBeLessThanOrEqual(390);
  expect(await score.evaluate(element=>element.scrollWidth<=element.clientWidth&&element.scrollLeft===0)).toBe(true);

  await page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    app.updateScore(0,[]);const first=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    app.updateScore(.5,[]);const next=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    (window as unknown as {__scoreXProgresses:boolean}).__scoreXProgresses=next>first;
    app.updateScore(7.99,[]);const endOfBar=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    app.updateScore(8,[]);const nextBar=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    (window as unknown as {__scoreBarWraps:boolean}).__scoreBarWraps=nextBar<endOfBar;
    for(let frame=0;frame<30;frame++)app.updateScore(8,[]);
  });
  expect(await page.evaluate(()=>(window as unknown as {__scoreXProgresses:boolean}).__scoreXProgresses)).toBe(true);
  expect(await page.evaluate(()=>(window as unknown as {__scoreBarWraps:boolean}).__scoreBarWraps)).toBe(true);
  await expect(page.locator('#playhead')).toHaveAttribute('data-row','2');
  expect(await score.evaluate(element=>element.scrollTop)).toBeGreaterThan(0);
  expect(await score.evaluate(element=>element.scrollLeft)).toBe(0);
  expect(await score.evaluate(element=>{
    const viewport=element.getBoundingClientRect();
    return [2,3].every(bar=>{
      const note=element.querySelector(`.score-note[data-score-bar="${bar}"]`);
      if(!note)return false;
      const bounds=note.getBoundingClientRect();
      return bounds.top<viewport.bottom&&bounds.bottom>viewport.top;
    });
  })).toBe(true);

  await page.setViewportSize({width:1440,height:900});
  await expect.poll(()=>svg.getAttribute('data-bars-per-line')).toBe('1');
});

test('single-line snare notation is available only when explicitly selected',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=Array.from({length:8},(_,index)=>({beat:index*.5,notation_beat:index*.5,notation_duration_beats:.5,instrument:'snare',note:38,hand:index%2?'L':'R'}));
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Snare Rudiment',meter_numerator:4,meter_denominator:4,hits,staff_mode:'single_line'});
  });
  await expect(page.locator('#notation svg')).toHaveAttribute('data-staff-lines','1');
});

test('notation uses Rust-classified instruments instead of guessing from MIDI note numbers',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=[{id:'mapped-snare',beat:0,notation_beat:0,notation_duration_beats:1,instrument:'snare',articulation:'rim',note:36,hand:'R'}];
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Mapped snare',meter_numerator:4,meter_denominator:4,hits});
  });
  await expect(page.locator('.score-note[data-midi-notes="36"]')).toHaveAttribute('data-instruments','snare');
  await expect(page.locator('.score-note[data-midi-notes="36"]')).toHaveAttribute('data-articulations','rim');
});

test('kit MIDI maps to drum staff positions with mixed rhythms and one-bar systems',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=[
      {beat:0,notation_beat:0,notation_duration_beats:.5,instrument:'kick',note:36,hand:'R',accent:true},
      {beat:0,notation_beat:0,notation_duration_beats:.5,instrument:'snare',note:38,hand:'R',accent:true},
      {beat:0,notation_beat:0,notation_duration_beats:.5,instrument:'closed_hat',note:42,hand:'R',accent:true},
      {beat:1.5,notation_beat:1.5,notation_duration_beats:.75,instrument:'snare',note:38,hand:'L',accent:false},
      {beat:2.5,notation_beat:2.5,notation_duration_beats:.25,instrument:'open_hat',articulation:'open',note:46,hand:'R',accent:false},
      {beat:2.25,notation_beat:2.25,notation_duration_beats:.25,instrument:'snare',note:38,hand:'R',accent:false},
      {beat:3,notation_beat:3,notation_duration_beats:.5,instrument:'snare',note:40,hand:'L',accent:false},
      {beat:4,notation_beat:4,notation_duration_beats:.5,instrument:'ride',note:51,hand:'R',accent:false},
      {beat:6,notation_beat:6,notation_duration_beats:.5,instrument:'tom',note:50,hand:'L',accent:false},
      {beat:7,notation_beat:7,notation_duration_beats:.5,instrument:'closed_hat',note:42,hand:'R',accent:false},
      {beat:9,notation_beat:9,notation_duration_beats:.5,instrument:'snare',note:38,hand:'L',accent:false},
      {beat:10,notation_beat:10,notation_duration_beats:.5,instrument:'crash',note:49,hand:'R',accent:true},
      {beat:12,notation_beat:12,notation_duration_beats:.5,instrument:'kick',note:36,hand:'R',accent:false},
      {beat:12.5,notation_beat:12.5,notation_duration_beats:.5,instrument:'snare',note:40,hand:'L',accent:false}
    ];
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Kit and mixed meter',meter_numerator:6,meter_denominator:8,hits});
  });
  const svg=page.locator('#notation svg');
  await expect(svg).toHaveAttribute('data-staff-lines','5');
  await expect(svg).toHaveAttribute('data-system-bar-counts');
  const layout=await svg.evaluate(element=>({
    counts:JSON.parse(element.getAttribute('data-system-bar-counts')!),
    widths:JSON.parse(element.getAttribute('data-system-widths')!),
    barsPerLine:Number(element.getAttribute('data-bars-per-line'))
  }));
  expect(layout.counts.reduce((sum:number,count:number)=>sum+count,0)).toBe(5);
  expect(layout.barsPerLine).toBe(1);
  expect(layout.counts.every((count:number)=>count===1)).toBe(true);
  expect(Math.max(...layout.widths)-Math.min(...layout.widths)).toBeLessThan(1);
  await expect(page.locator('.score-measure-number')).toHaveCount(5);
  await expect(page.locator('.score-barline')).toHaveCount(0);
  await expect(page.locator('[data-score-rest="true"]').first()).toBeVisible();
  await expect(page.locator('.score-note[data-beat="1.5"]')).toHaveAttribute('data-dotted','true');
  const chord=page.locator('.score-note[data-beat="0"]');
  await expect(chord).toHaveAttribute('data-midi-notes','36,38,42');
  const chordY=await chord.locator('.vf-notehead').evaluateAll(heads=>heads.map(head=>(head as SVGGraphicsElement).getBBox().y));
  expect(new Set(chordY).size).toBeGreaterThan(1);
  await expect(page.locator('.score-note[data-beat="2.5"] .open-hat-articulation')).toHaveCount(1);
  await expect(page.locator('.score-note[data-beat="2.5"]')).toHaveAttribute('data-articulations','open');
});

test('triplet onsets render as grouped triplet notation',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=Array.from({length:12},(_,index)=>({beat:index/3,notation_beat:index/3,notation_duration_beats:1/3,instrument:'snare',note:38,hand:index%2?'L':'R'}));
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Triplet Test',meter_numerator:4,meter_denominator:4,hits});
  });
  await expect(page.locator('.score-note[data-written-duration="8t"]')).toHaveCount(12);
  await expect(page.locator('.vf-tuplet')).toHaveCount(4);
});

test('playhead interpolates between noteheads and aligns with each note beat',async({page})=>{
  await page.goto('/');
  // The hidden #playhead line's data-x mirror only while the opt-in
  // perfCounters channel is enabled; normal playback writes nothing to it.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const hit=page.locator('.score-note[data-beat="1"]');
  const headX=await hit.locator('.vf-notehead > text').evaluate(head=>{
    const bounds=(head as SVGGraphicsElement).getBBox();return bounds.x+bounds.width/2;
  });
  const xAtBeat=async(beat:number)=>page.evaluate(value=>{
    (window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(value,[]);
    return Number(document.querySelector('#playhead')?.getAttribute('data-x'));
  },beat);
  const exact=await xAtBeat(1);
  const before=await xAtBeat(.99);
  const between=await xAtBeat(1.25);
  const after=await xAtBeat(1.5);
  expect(exact).toBeCloseTo(headX,1);
  expect(before).toBeLessThan(exact);
  expect(between).toBeGreaterThan(exact);
  expect(between).toBeLessThan(after);
});

test('playhead keeps an even beat spacing across measures with different rhythms',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=[
      ...Array.from({length:4},(_,index)=>({beat:index,notation_beat:index,notation_duration_beats:1,instrument:'snare',note:38,hand:index%2?'L':'R'})),
      {beat:4,notation_beat:4,notation_duration_beats:2,instrument:'snare',note:38,hand:'R'},
      {beat:6,notation_beat:6,notation_duration_beats:2,instrument:'snare',note:38,hand:'L'},
      ...Array.from({length:8},(_,index)=>({beat:8+index*.5,notation_beat:8+index*.5,notation_duration_beats:.5,instrument:'snare',note:38,hand:index%2?'L':'R'}))
    ];
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Different rhythms',meter_numerator:4,meter_denominator:4,hits});
  });
  await expect(page.locator('#notation svg')).toHaveAttribute('data-bars-per-line','1');
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const beatSpacing=await page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    return Array.from({length:3},(_,bar)=>Array.from({length:7},(_,step)=>{
      const start=bar*4+.25+step*.5;
      app.updateScore(start,[]);const before=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
      app.updateScore(start+.5,[]);const after=Number(document.querySelector('#playhead')?.getAttribute('data-x'));
      return after-before;
    })).flat();
  });
  expect(Math.max(...beatSpacing)-Math.min(...beatSpacing)).toBeLessThan(beatSpacing.reduce((sum,value)=>sum+value,0)/beatSpacing.length*.2);
});

test('playhead keeps a constant visual speed through the end of the final bar',async({page})=>{
  await page.goto('/');
  // The hidden #playhead line's data-x mirror only while the opt-in
  // perfCounters channel is enabled; normal playback writes nothing to it.
  await page.evaluate(() => (window as any).rudiment.setDiagnostic('perfCounters', true));
  const measureDistances=()=>page.evaluate(()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    const positions=[14.5,15,15.5,16].map(beat=>{
      app.updateScore(beat,[]);
      return Number(document.querySelector('#playhead')?.getAttribute('data-x'));
    });
    return positions.slice(1).map((x,index)=>x-positions[index]);
  });
  let distances=await measureDistances();
  const reference=(distances[0]+distances[1])/2;
  expect(distances[2]).toBeGreaterThan(reference*.9);
  expect(distances[2]).toBeLessThan(reference*1.1);
  await page.setViewportSize({width:390,height:844});
  await expect.poll(()=>page.locator('#notation svg').getAttribute('data-bars-per-line')).toBe('1');
  distances=await measureDistances();
  expect(Math.max(...distances)-Math.min(...distances)).toBeLessThan(1);
});

test('note glyphs keep their color and opacity as the playhead passes',async({page})=>{
  await page.goto('/');
  const first=page.locator('.score-note[data-beat="0"]');
  const before=await first.evaluate(note=>{
    const head=note.querySelector('.vf-notehead > text')!;
    return {fill:getComputedStyle(head).fill,opacity:getComputedStyle(note).opacity,filter:getComputedStyle(note).filter};
  });
  await page.evaluate(()=>{
    const update=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore;
    for(const beat of [0,1,2,3.5,4,8])update(beat,[]);
  });
  const after=await first.evaluate(note=>{
    const head=note.querySelector('.vf-notehead > text')!;
    return {fill:getComputedStyle(head).fill,opacity:getComputedStyle(note).opacity,filter:getComputedStyle(note).filter};
  });
  expect(after).toEqual(before);
  expect(after.fill).toBe('rgb(244, 240, 231)');
});

test('notation theme defaults to dark from the first render and respects a saved light preference after reload',async({page})=>{
  await page.goto('/');
  await expect(page.locator('#notation svg')).toHaveCount(1);
  await expect(page.locator('.score-measure-number').first()).toBeVisible();
  await expect(page.locator('#score-card')).toHaveClass(/notation-dark/);
  const notationColors=()=>{
    return page.evaluate(()=>{
      const number=document.querySelector('.score-measure-number') as SVGTextElement|null;
      if(!number)throw new Error('notation chrome missing');
      return {measureNumber:getComputedStyle(number).fill};
    });
  };
  const dark=await notationColors();
  expect(dark.measureNumber).toBe('rgb(158, 169, 163)');
  await expect(page.locator('.score-view-controls')).toHaveCount(0);
  await page.getByRole('button',{name:'Open settings'}).click();
  const darkToggle=page.locator('#settings-dialog').getByLabel('Dark notation');
  await expect(darkToggle).toBeChecked();
  await darkToggle.uncheck();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  expect(await notationColors()).toEqual({measureNumber:'rgb(102, 109, 104)'});
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);
  await page.reload();
  await expect(page.locator('#notation svg')).toHaveCount(1);
  await expect(page.locator('#score-card')).not.toHaveClass(/notation-dark/);
  expect(await notationColors()).toEqual({measureNumber:'rgb(102, 109, 104)'});
  await page.getByRole('button',{name:'Open settings'}).click();
  await expect(page.locator('#settings-dialog').getByLabel('Dark notation')).not.toBeChecked();
  await page.locator('#settings-dialog').getByLabel('Dark notation').check();
  await page.getByRole('button',{name:'Close settings'}).first().click();
  await expect(page.locator('#score-card')).toHaveClass(/notation-dark/);
});

test('notehead feedback and unmatched strike markers stay at their own timestamps',async({page})=>{
  await page.goto('/');
  const hit=page.locator('.score-note[data-beat="1"]');
  const originalFill=await hit.locator(':scope > .vf-notehead > text').first().evaluate(element=>getComputedStyle(element).fill);
  const originalOpacity=await hit.evaluate(element=>getComputedStyle(element).opacity);
  await page.evaluate(()=>(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(1,[
    {expected_beat:1,actual_beat:1.01,judgement:'perfect',error_ms:4,excellent:true,event_id:'hit'},
    {expected_beat:null,actual_beat:1.25,judgement:'extra',error_ms:0,excellent:false,event_id:'extra'}
  ]));
  await expect(hit).toHaveAttribute('data-judgement','perfect');
  await expect(hit).not.toHaveClass(/excellent-flash/);
  expect(await hit.locator(':scope > .vf-notehead > text').first().evaluate(element=>getComputedStyle(element).fill)).toBe('rgb(13, 118, 83)');
  await expect(hit.locator(':scope > .vf-notehead').first()).toHaveAttribute('aria-label','perfect +4 milliseconds');
  const halo=hit.locator(':scope > .vf-notehead > .judgement-halo');
  await expect(halo).toHaveCount(1);
  expect(await halo.evaluate(element=>getComputedStyle(element).fill)).toBe('rgb(22, 132, 95)');
  await expect.poll(async()=>Number(await halo.evaluate(element=>getComputedStyle(element).opacity))).toBeGreaterThan(.6);
  const haloSize=await halo.evaluate(element=>{
    const head=element.parentElement!.querySelector(':scope > text') as SVGGraphicsElement,bounds=head.getBBox();
    return {radius:Number(element.getAttribute('r')),headWidth:bounds.width};
  });
  expect(haloSize.radius).toBeCloseTo(haloSize.headWidth*.84,5);
  expect(await halo.evaluate(element=>getComputedStyle(element).filter)).not.toContain('drop-shadow');
  expect(await halo.evaluate(element=>element.compareDocumentPosition(element.parentElement!.querySelector(':scope > text')!)&Node.DOCUMENT_POSITION_FOLLOWING)).toBeTruthy();
  const marker=page.locator('.unmatched-hit-marker');await expect(marker).toHaveCount(1);await expect(marker).toHaveAttribute('data-beat','1.25');
  const markerX=Number(await marker.getAttribute('cx')),expectedX=await hit.evaluate(element=>{const box=(element as SVGGElement).getBBox();return box.x+box.width/2;});expect(markerX).not.toBeCloseTo(expectedX,1);
  const unmatchedY=await marker.evaluate(element=>{
    const notes=[...document.querySelectorAll<SVGGElement>('.score-note')];
    const nearest=notes.reduce((best,note)=>Math.abs(Number(note.dataset.beat)-1.25)<Math.abs(Number(best.dataset.beat)-1.25)?note:best,notes[0]);
    const head=nearest.querySelector('.vf-notehead > text')!,markerRect=element.getBoundingClientRect(),headRect=head.getBoundingClientRect();
    return {marker:markerRect.y+markerRect.height/2,head:headRect.y+headRect.height/2};
  });
  expect(unmatchedY.marker).toBeCloseTo(unmatchedY.head,0);
  await page.evaluate(()=>(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(1.5,[{expected_beat:1,actual_beat:null,judgement:'missed',error_ms:0,excellent:false,event_id:null}]));
  await expect(hit).toHaveAttribute('data-judgement','missed');
  await expect(hit.locator('.judgement-halo')).toHaveCount(0);
  await expect(hit.locator('.missed-note-marker')).toHaveCount(0);
  await expect(hit.locator(':scope > .vf-notehead > circle')).toHaveCount(0);
  expect(await hit.locator(':scope > .vf-notehead > text').first().evaluate(element=>getComputedStyle(element).fill)).toBe(originalFill);

  await page.getByRole('button',{name:/Start practice/}).click();
  await page.keyboard.press('r');
  await expect(page.getByRole('button',{name:/Start practice/})).toBeVisible();
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  expect(await hit.evaluate(element=>getComputedStyle(element).opacity)).toBe(originalOpacity);
  await expect(marker).toHaveCount(0);
});

test('adding live feedback preserves existing notehead feedback nodes',async({page})=>{
  await page.goto('/');
  const preserved=await page.evaluate(async()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    // Coalesced feedback paints as a macrotask after the fence frame's
    // rendering steps, so a following animation frame observes the painted
    // DOM deterministically.
    const haloPainted=()=>document.querySelectorAll('.judgement-halo').length;
    const until=(condition:()=>boolean)=>new Promise<void>(resolve=>{
      const step=()=>{if(condition())resolve();else requestAnimationFrame(step);};
      requestAnimationFrame(step);
    });
    const first={expected_beat:0,actual_beat:0,judgement:'good',error_ms:20,excellent:false,event_id:'first'};
    const second={expected_beat:.5,actual_beat:.5,judgement:'perfect',error_ms:2,excellent:true,event_id:'second'};
    app.updateScore(.25,[first]);
    await until(()=>haloPainted()>=1);
    const original=document.querySelector('.score-note[data-beat="0"] .judgement-halo');
    app.updateScore(.75,[first,second]);
    await until(()=>haloPainted()>=2);
    return Boolean(original)&&original===document.querySelector('.score-note[data-beat="0"] .judgement-halo');
  });
  expect(preserved).toBe(true);
  await expect(page.locator('.judgement-halo')).toHaveCount(2);
});

test('confirmed judgements reuse visually unchanged notation feedback',async({page})=>{
  await page.addInitScript(()=>{(window as any).__RUDIMENT_PERF__=true;});
  await page.goto('/');
  const result=await page.evaluate(async()=>{
    type Judgement={expected_id?:string|null,expected_beat:number|null,actual_beat:number|null,instrument?:string,judgement:string,error_ms:number,excellent:boolean,note_score?:number,event_id:string|null,confirmed?:boolean};
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:Judgement[]):void,resetPerformanceDiagnostics():void,performanceDiagnostics():Record<string,number[]>}}).rudiment;
    const note=()=>document.querySelector<SVGGElement>('.score-note[data-beat="1"]')!;
    const head=()=>note().querySelector<SVGGElement>('.vf-notehead')!;
    const halo=()=>note().querySelector<SVGCircleElement>('.judgement-halo');
    const until=(condition:()=>boolean)=>new Promise<void>(resolve=>{
      const step=()=>{if(condition())resolve();else requestAnimationFrame(step);};
      requestAnimationFrame(step);
    });
    // Feedback paints as a macrotask after the fence frame's rendering steps.
    const settle=()=>new Promise<void>(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));
    const provisional:Judgement={expected_id:'issue-39-note',expected_beat:1,actual_beat:1.01,instrument:'snare',judgement:'perfect',error_ms:4,excellent:true,note_score:100,event_id:'issue-39-event',confirmed:false};
    app.updateScore(1,[provisional]);
    await until(()=>Boolean(halo()));
    app.resetPerformanceDiagnostics();
    const originalHalo=halo();
    const records:MutationRecord[]=[];
    const observer=new MutationObserver(list=>records.push(...list));
    observer.observe(note(),{subtree:true,childList:true,attributes:true});
    // Confirmation changes identity and final score but not the halo, colour
    // or text alternative, so the projection must not touch the DOM.
    app.updateScore(1.1,[{...provisional,confirmed:true}]);
    await settle();
    const confirmation={records:records.length,haloReused:halo()===originalHalo,label:head().getAttribute('aria-label')};
    const confirmationDiagnostics=app.performanceDiagnostics();
    // A repeated confirmation is also visually identical.
    records.length=0;
    app.updateScore(1.2,[{...provisional,confirmed:true}]);
    await settle();
    const repeated={records:records.length,haloReused:halo()===originalHalo};
    // A real timing correction rewrites the text alternative in place.
    records.length=0;
    app.updateScore(1.3,[{...provisional,confirmed:true,error_ms:30}]);
    await settle();
    const correction={records:records.length,haloReused:halo()===originalHalo,label:head().getAttribute('aria-label')};
    const correctionDiagnostics=app.performanceDiagnostics();
    // A different timing classification updates colour and text on the same
    // halo node rather than replacing it.
    records.length=0;
    app.updateScore(1.35,[{...provisional,confirmed:true,judgement:'early',error_ms:-60,excellent:false}]);
    await settle();
    const reclassified={records:records.length,haloReused:halo()===originalHalo,judgement:head().getAttribute('data-judgement'),label:head().getAttribute('aria-label')};
    observer.disconnect();
    app.updateScore(1.4,[{...provisional,actual_beat:null,judgement:'missed',error_ms:0,excellent:false,event_id:null,confirmed:true}]);
    await until(()=>!halo());
    const missed={halo:Boolean(halo()),judgement:note().getAttribute('data-judgement'),headJudgement:head().getAttribute('data-judgement'),role:head().getAttribute('role'),label:head().getAttribute('aria-label')};
    return {confirmation,repeated,correction,reclassified,missed,confirmationDiagnostics,correctionDiagnostics};
  });
  expect(result.confirmation).toEqual({records:0,haloReused:true,label:'perfect +4 milliseconds'});
  expect(result.repeated).toEqual({records:0,haloReused:true});
  expect(result.correction.haloReused).toBe(true);
  expect(result.correction.label).toBe('perfect +30 milliseconds');
  expect(result.correction.records).toBeGreaterThan(0);
  expect(result.reclassified.haloReused).toBe(true);
  expect(result.reclassified.judgement).toBe('early');
  expect(result.reclassified.label).toBe('early -60 milliseconds');
  expect(result.missed).toEqual({halo:false,judgement:'missed',headJudgement:'missed',role:'img',label:'missed'});
  expect(result.confirmationDiagnostics.feedback_visible_mutations).toEqual([0]);
  expect(result.confirmationDiagnostics.feedback_geometry_fallbacks).toEqual([0]);
  expect(result.confirmationDiagnostics.feedback_reused_judgements).toEqual([1]);
  expect(result.correctionDiagnostics.feedback_visible_mutations?.at(-1)).toBe(1);
  expect(result.correctionDiagnostics.feedback_geometry_fallbacks?.at(-1)).toBe(0);
  expect(result.correctionDiagnostics.feedback_reused_judgements?.at(-1)).toBe(0);
});

test('chord feedback keeps each notehead halo across confirmation, correction and resize',async({page})=>{
  await page.addInitScript(()=>{(window as any).__RUDIMENT_PERF__=true;});
  await page.goto('/');
  const result=await page.evaluate(async()=>{
    type Judgement={expected_beat:number,actual_beat:number|null,instrument:string,judgement:string,error_ms:number,excellent:boolean,note_score?:number,event_id:string|null,confirmed?:boolean};
    const app=(window as unknown as {rudiment:{renderScore(exercise:unknown):void,updateScore(beat:number,items:Judgement[]):void}}).rudiment;
    app.renderScore({title:'Chord feedback',meter_numerator:4,meter_denominator:4,hits:[
      {beat:0,notation_beat:0,notation_duration_beats:1,instrument:'kick',note:36,hand:'R'},
      {beat:0,notation_beat:0,notation_duration_beats:1,instrument:'snare',note:38,hand:'L'},
      {beat:0,notation_beat:0,notation_duration_beats:1,instrument:'closed_hat',note:42,hand:'R'}
    ]});
    const note=()=>document.querySelector<SVGGElement>('.score-note[data-beat="0"]')!;
    const heads=()=>[...note().querySelectorAll<SVGGElement>('.vf-notehead')];
    const halos=()=>[...note().querySelectorAll<SVGCircleElement>('.judgement-halo')];
    const until=(condition:()=>boolean)=>new Promise<void>(resolve=>{
      const step=()=>{if(condition())resolve();else requestAnimationFrame(step);};
      requestAnimationFrame(step);
    });
    const settle=()=>new Promise<void>(resolve=>requestAnimationFrame(()=>setTimeout(resolve,0)));
    await until(()=>heads().length===3);
    const kick:Judgement={expected_beat:0,actual_beat:0,instrument:'kick',judgement:'perfect',error_ms:0,excellent:true,note_score:100,event_id:'chord-kick',confirmed:false};
    const snare:Judgement={expected_beat:0,actual_beat:0,instrument:'snare',judgement:'good',error_ms:30,excellent:false,note_score:90,event_id:'chord-snare',confirmed:false};
    const hat:Judgement={expected_beat:0,actual_beat:0,instrument:'closed_hat',judgement:'early',error_ms:-60,excellent:false,note_score:53.7,event_id:'chord-hat',confirmed:false};
    app.updateScore(0,[kick,snare,hat]);
    await until(()=>halos().length===3);
    const originals=halos();
    const originalLabels=heads().map(head=>head.getAttribute('aria-label')).sort();
    const records:MutationRecord[]=[];
    const observer=new MutationObserver(list=>records.push(...list));
    observer.observe(note(),{subtree:true,childList:true,attributes:true});
    app.updateScore(0.1,[{...kick,confirmed:true},{...snare,confirmed:true},{...hat,confirmed:true}]);
    await settle();
    const confirmation={records:records.length,halosReused:originals.every(circle=>halos().includes(circle)),labels:heads().map(head=>head.getAttribute('aria-label')).sort()};
    records.length=0;
    app.updateScore(0.2,[{...kick,confirmed:true},{...snare,confirmed:true,error_ms:40},{...hat,confirmed:true}]);
    await settle();
    const correction={records:records.length,halosReused:originals.every(circle=>halos().includes(circle)),labels:heads().map(head=>head.getAttribute('aria-label')).sort()};
    records.length=0;
    app.updateScore(0.3,[{...kick,confirmed:true,actual_beat:null,judgement:'missed',error_ms:0,excellent:false,event_id:null},{...snare,confirmed:true,error_ms:40},{...hat,confirmed:true}]);
    await until(()=>halos().length===2);
    const missed={records:records.length,halos:halos().length,labels:heads().map(head=>head.getAttribute('aria-label')).sort(),groupJudgement:note().getAttribute('data-judgement')};
    observer.disconnect();
    return {originalLabels,confirmation,correction,missed};
  });
  expect(result.originalLabels).toEqual(['early -60 milliseconds','good +30 milliseconds','perfect +0 milliseconds']);
  expect(result.confirmation).toEqual({records:0,halosReused:true,labels:result.originalLabels});
  expect(result.correction.halosReused).toBe(true);
  expect(result.correction.labels).toEqual(['early -60 milliseconds','good +40 milliseconds','perfect +0 milliseconds']);
  expect(result.correction.records).toBeGreaterThan(0);
  expect(result.missed).toMatchObject({halos:2,labels:['early -60 milliseconds','good +40 milliseconds','missed'],groupJudgement:null});
  // Re-engraving after a viewport resize restores the projection from the
  // latest judgements without leaving stale halos or labels behind.
  await page.setViewportSize({width:1000,height:800});
  await expect(page.locator('.score-note[data-beat="0"] .judgement-halo')).toHaveCount(2);
  await expect(page.locator('.score-note[data-beat="0"] .vf-notehead[aria-label="good +40 milliseconds"]')).toHaveCount(1);
  await expect(page.locator('.score-note[data-beat="0"] .vf-notehead[aria-label="missed"]')).toHaveCount(1);
  await expect(page.locator('.score-note[data-beat="0"] .vf-notehead[aria-label="early -60 milliseconds"]')).toHaveCount(1);
});

test('unmatched marker positions preserve millisecond offsets without rhythmic snapping',async({page})=>{
  await page.goto('/');
  const offsets=[0,7,20,43,80,-35,-91];
  await page.evaluate(values=>{
    const baseBeat=1.5;
    (window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(2,values.map((offset,index)=>({
      expected_beat:null,actual_beat:baseBeat+offset/1000,judgement:'extra',error_ms:0,excellent:false,event_id:`precision-${index}`
    })));
  },offsets);
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(offsets.length);
  const markers=await page.locator('.unmatched-hit-marker').evaluateAll(elements=>elements.map(element=>({
    beat:Number((element as SVGCircleElement).dataset.beat),x:Number(element.getAttribute('cx'))
  })));
  expect(markers).toHaveLength(offsets.length);
  expect(new Set(markers.map(marker=>marker.x)).size).toBe(offsets.length);
  for(let index=0;index<offsets.length;index++)expect(markers[index].beat).toBeCloseTo(1.5+offsets[index]/1000,10);
  const scale=(markers[4].x-markers[0].x)/.08;
  expect(scale).toBeGreaterThan(0);
  for(let index=0;index<offsets.length;index++)expect(markers[index].x).toBeCloseTo(markers[0].x+offsets[index]/1000*scale,5);
});

test('keyed unmatched marker updates only touch the markers that changed',async({page})=>{
  await page.goto('/');
  const result=await page.evaluate(async()=>{
    const app=(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment;
    const until=(condition:()=>boolean)=>new Promise<void>(resolve=>{
      const step=()=>{if(condition())resolve();else requestAnimationFrame(step);};
      requestAnimationFrame(step);
    });
    const markers=()=>[...document.querySelectorAll('.unmatched-hit-marker')] as SVGCircleElement[];
    const markerSet=()=>new Set(markers());
    const beatKey=(beat:number)=>Math.round(beat*1e3);
    const marker=(beat:number)=>markers().find(element=>beatKey(Number(element.dataset.beat))===beatKey(beat))!;
    const markersLayer=document.querySelector('#unmatched-markers')!;
    const observedNodes:Node[]=[];
    // MutationObserver delivers queued records to its callback, so accumulate
    // them there; takeRecords only drains what the callback has not seen yet.
    const observer=new MutationObserver(records=>{
      for(const record of records)observedNodes.push(...record.addedNodes,...record.removedNodes);
    });
    observer.observe(markersLayer,{childList:true});
    const records=()=>{observer.takeRecords();return observedNodes.splice(0);};
    const base=(index:number)=>1.125+index*.02;
    const initial=Array.from({length:200},(_,index)=>({
      expected_beat:null,actual_beat:base(index),judgement:'extra',error_ms:0,excellent:false,event_id:`keyed-${index}`
    }));
    app.updateScore(2,initial);
    await until(()=>markers().length===200);
    records();
    const originals=markers();
    // Confirmation-only projection: identical content must not recreate nodes.
    app.updateScore(2,[...initial]);
    await until(()=>markers().length===200);
    const confirmationRecreated=records().filter(node=>(node as SVGCircleElement).classList?.contains('unmatched-hit-marker')).length;
    // One additional strike appends one node; a corrected strike rewrites its
    // keyed circle in place; every other circle is reused.
    const correction={...initial[100],judgement:'wrong_instrument',actual_beat:base(100)+.004};
    const addedBeat=base(200);
    app.updateScore(2,[...initial.slice(0,100),correction,...initial.slice(101),{
      expected_beat:null,actual_beat:addedBeat,judgement:'extra',error_ms:0,excellent:false,event_id:'keyed-200'
    }]);
    await until(()=>markers().length===201);
    const growMutations=records().filter(node=>(node as SVGCircleElement).classList?.contains('unmatched-hit-marker'));
    const current=markerSet();
    const preserved=originals.every((element,index)=>index===100||current.has(element));
    const correctedElement=marker(base(100)+.004);
    const corrected=originals[100]===correctedElement&&correctedElement.dataset.judgement==='wrong_instrument';
    const orderAfterGrow=markers().map(element=>beatKey(Number(element.dataset.beat)));
    const expectedOrder=[...initial.slice(0,100).map(item=>beatKey(item.actual_beat)),beatKey(correction.actual_beat),...initial.slice(101).map(item=>beatKey(item.actual_beat)),beatKey(addedBeat)];
    // Evicting the oldest strike removes exactly that node.
    app.updateScore(2,[...initial.slice(1,100),correction,...initial.slice(101),{
      expected_beat:null,actual_beat:addedBeat,judgement:'extra',error_ms:0,excellent:false,event_id:'keyed-200'
    }]);
    await until(()=>markers().length===200);
    const evictMutations=records().filter(node=>(node as SVGCircleElement).classList?.contains('unmatched-hit-marker'));
    const evictedSet=markerSet();
    return {
      confirmationRecreated,
      growAdded:growMutations.filter(node=>evictedSet.has(node as SVGCircleElement)).length,
      growRemoved:growMutations.filter(node=>!evictedSet.has(node as SVGCircleElement)).length,
      preserved,
      corrected,
      orderKept:orderAfterGrow.length===expectedOrder.length&&orderAfterGrow.every((beat,index)=>beat===expectedOrder[index]),
      evictedGone:!evictedSet.has(originals[0]),
      evictRemovedOldest:evictMutations.includes(originals[0]),
      evictKeptOthers:evictMutations.filter(node=>node!==originals[0]).length===0
    };
  });
  expect(result.confirmationRecreated).toBe(0);
  expect(result.growAdded).toBe(1);
  expect(result.growRemoved).toBe(0);
  expect(result.preserved).toBe(true);
  expect(result.corrected).toBe(true);
  expect(result.evictedGone).toBe(true);
  expect(result.evictRemovedOldest).toBe(true);
  expect(result.evictKeptOthers).toBe(true);
});

test('an unmatched strike before a bar line stays on the preceding system',async({page})=>{
  await page.goto('/');
  await page.evaluate(()=>(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(4,[{
    expected_beat:null,actual_beat:3.999,judgement:'extra',error_ms:0,excellent:false,event_id:'before-bar-line'
  }]));
  const marker=page.locator('.unmatched-hit-marker');
  await expect(marker).toHaveAttribute('data-system-row','0');
  const alignment=await marker.evaluate(element=>{
    const centre=(target:Element)=>{const box=target.getBoundingClientRect();return box.top+box.height/2;};
    const row0=document.querySelector('.score-note[data-system-row="0"] .vf-notehead > text')!;
    const row1=document.querySelector('.score-note[data-system-row="1"] .vf-notehead > text')!;
    const markerY=centre(element);
    return {row0:Math.abs(markerY-centre(row0)),row1:Math.abs(markerY-centre(row1))};
  });
  expect(alignment.row0).toBeLessThan(2);
  expect(alignment.row1).toBeGreaterThan(20);
});

test('restarting practice clears the previous session note colours',async({page})=>{
  await page.goto('/');
  const hit=page.locator('.score-note[data-beat="1"]');
  const originalFill=await hit.locator(':scope > .vf-notehead > text').first().evaluate(element=>getComputedStyle(element).fill);
  await page.getByRole('button',{name:/Start practice/}).click();
  await page.evaluate(()=>(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(1,[{expected_beat:1,actual_beat:1,judgement:'good',error_ms:30,excellent:false,event_id:'previous-session-hit'}]));
  await expect(hit).toHaveAttribute('data-judgement','good');
  await expect(hit.locator('.judgement-halo')).toHaveCount(1);
  expect(await hit.locator(':scope > .vf-notehead > text').first().evaluate(element=>getComputedStyle(element).fill)).toBe('rgb(36, 147, 87)');

  await page.getByRole('button',{name:/Restart/}).click();
  await expect(page.getByRole('button',{name:/Pause/})).toBeVisible();
  await page.getByRole('button',{name:/Pause/}).click();
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await expect(hit).not.toHaveAttribute('data-judgement','good');
  await expect(hit.locator('.judgement-halo')).toHaveCount(0);
  expect(await hit.locator(':scope > .vf-notehead > text').first().evaluate(element=>getComputedStyle(element).fill)).toBe(originalFill);
});

test('all five timing judgements colour the notehead and expose text alternatives',async({page})=>{
  await page.goto('/');
  const missedHead=page.locator('.score-note[data-beat="2"] .vf-notehead > text').first();
  const missedOriginalFill=await missedHead.evaluate(element=>getComputedStyle(element).fill);
  await page.evaluate(()=>(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(2,[
    {expected_beat:0,actual_beat:0,judgement:'perfect',error_ms:0,excellent:true,note_score:100,event_id:'perfect'},
    {expected_beat:.5,actual_beat:.53,judgement:'good',error_ms:30,excellent:false,note_score:90,event_id:'good'},
    {expected_beat:1,actual_beat:.94,judgement:'early',error_ms:-60,excellent:false,note_score:53.7,event_id:'early'},
    {expected_beat:1.5,actual_beat:1.56,judgement:'late',error_ms:60,excellent:false,note_score:53.7,event_id:'late'},
    {expected_beat:2,actual_beat:null,judgement:'missed',error_ms:0,excellent:false,note_score:0,event_id:null}
  ]));
  const expected=[
    {beat:'0',judgement:'perfect',fill:'rgb(13, 118, 83)',label:'perfect +0 milliseconds'},
    {beat:'0.5',judgement:'good',fill:'rgb(36, 147, 87)',label:'good +30 milliseconds'},
    {beat:'1',judgement:'early',fill:'rgb(197, 91, 20)',label:'early -60 milliseconds'},
    {beat:'1.5',judgement:'late',fill:'rgb(112, 64, 167)',label:'late +60 milliseconds'},
    {beat:'2',judgement:'missed',fill:missedOriginalFill,label:'missed'}
  ];
  for(const item of expected){
    const note=page.locator(`.score-note[data-beat="${item.beat}"]`).first(),head=note.locator(':scope > .vf-notehead').first();
    await expect(note).toHaveAttribute('data-judgement',item.judgement);
    await expect(head).toHaveAttribute('aria-label',item.label);
    expect(await head.locator(':scope > text').first().evaluate(element=>getComputedStyle(element).fill)).toBe(item.fill);
  }
  await expect(page.locator('.score-note[data-beat="2"] .judgement-halo')).toHaveCount(0);
  await expect(page.locator('.score-note[data-beat="2"] .missed-note-marker')).toHaveCount(0);
});

test('missed notes keep their original notehead color',async({page})=>{
  await page.goto('/');
  const note=page.locator('.score-note[data-beat="2"]').first();
  const notehead=note.locator('.vf-notehead').first();
  const glyph=notehead.locator(':scope > text').first();
  const originalFill=await glyph.evaluate(element=>getComputedStyle(element).fill);
  await page.evaluate(()=>(window as unknown as {rudiment:{updateScore(beat:number,items:unknown[]):void}}).rudiment.updateScore(2,[
    {expected_beat:2,actual_beat:null,judgement:'missed',error_ms:0,excellent:false,event_id:null}
  ]));
  await expect(note).toHaveAttribute('data-judgement','missed');
  await expect(notehead).toHaveAttribute('data-judgement','missed');
  expect(await glyph.evaluate(element=>getComputedStyle(element).fill)).toBe(originalFill);
  await expect(notehead.locator(':scope > .judgement-halo')).toHaveCount(0);
  await expect(notehead.locator(':scope > circle')).toHaveCount(0);
});

test('rapid repeated monitored strikes allocate an audio voice for every hit', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => { const prototype=AudioBufferSourceNode.prototype,original=prototype.start;(window as unknown as {__voiceStarts:number}).__voiceStarts=0;prototype.start=function(...args){(window as unknown as {__voiceStarts:number}).__voiceStarts++;return original.apply(this,args as [number]);}; });
  await page.evaluate(()=>(window as unknown as {rudiment:{ensureAudio():Promise<void>}}).rudiment.ensureAudio());
  await expect.poll(()=>page.evaluate(()=>(window as any).rudiment.audioDiagnostics().sampleLayers)).toBe(4);
  const levels=await page.evaluate(()=>(window as unknown as {rudiment:{audioDiagnostics():{layerPeaks:number[],layerGains:number[],velocityGains:number[],velocityLayers:Array<Array<{index:number,weight:number}>>},playSnare(velocity:number):boolean}}).rudiment.audioDiagnostics());
  expect(levels.layerPeaks).toHaveLength(4);
  expect(levels.layerGains).toHaveLength(4);
  for(let index=0;index<4;index++)expect(levels.layerPeaks[index]*levels.layerGains[index]).toBeCloseTo(.32,2);
  expect(levels.velocityGains).toHaveLength(127);expect(levels.velocityGains[0]).toBeGreaterThan(0);expect(levels.velocityGains[126]).toBeCloseTo(1,5);expect(levels.velocityGains[126]/levels.velocityGains[0]).toBeGreaterThan(30);
  for(let index=1;index<127;index++){expect(levels.velocityGains[index]).toBeGreaterThan(levels.velocityGains[index-1]);expect(levels.velocityGains[index]-levels.velocityGains[index-1]).toBeLessThan(.03);}
  for(const blend of levels.velocityLayers)expect(blend.reduce((sum,layer)=>sum+layer.weight*layer.weight,0)).toBeCloseTo(1,5);
  const beforeLow=await page.evaluate(()=>(window as unknown as {__voiceStarts:number}).__voiceStarts);expect(await page.evaluate(()=>(window as unknown as {rudiment:{playSnare(velocity:number):boolean}}).rudiment.playSnare(1))).toBe(true);await expect.poll(()=>page.evaluate(()=>(window as unknown as {__voiceStarts:number}).__voiceStarts)).toBeGreaterThan(beforeLow);
  const beforeZero=await page.evaluate(()=>(window as unknown as {__voiceStarts:number}).__voiceStarts);expect(await page.evaluate(()=>(window as unknown as {rudiment:{playSnare(velocity:number):boolean}}).rudiment.playSnare(0))).toBe(false);expect(await page.evaluate(()=>(window as unknown as {__voiceStarts:number}).__voiceStarts)).toBe(beforeZero);
  await page.evaluate(() => {for(let i=0;i<40;i++)window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',bubbles:true}));});
  await expect.poll(()=>page.evaluate(()=>(window as unknown as {__voiceStarts:number}).__voiceStarts)).toBeGreaterThanOrEqual(41);
});

test('kick and hi-hat samples play independently and closed hi-hat chokes only open hi-hat', async ({ page }) => {
  await page.goto('/');
  await page.evaluate(() => (window as any).rudiment.ensureAudio());
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().drumSampleCount)).toBe(9);
  expect(await page.evaluate(() => (window as any).rudiment.playDrum('open_hat', 'open', 100))).toBe(true);
  // Velocity 100 blends the two hardest open-hat recordings, so two voices
  // of the same instrument ring together until the choke cuts them.
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().openHatVoices)).toBe(2);
  expect(await page.evaluate(() => (window as any).rudiment.playDrum('kick', 'center', 110))).toBe(true);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().openHatVoices)).toBe(2);
  expect(await page.evaluate(() => (window as any).rudiment.playDrum('closed_hat', 'closed', 90))).toBe(true);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().openHatVoices)).toBe(0);
  const starts = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().drumStarts);
  expect(starts).toMatchObject({ kick: 1, closed_hat: 1, open_hat: 1 });
});

test('reference drums can follow written notes instead of physical hits', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  const playbackMode = page.getByLabel('Reference drum timing');
  await playbackMode.selectOption('notes');
  await expect(playbackMode).toHaveValue('notes');
  await expect.poll(() => page.evaluate(() => new Promise<string | undefined>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const get = request.result.transaction('settings').objectStore('settings').get('app');
      get.onerror = () => reject(get.error);
      get.onsuccess = () => resolve(get.result?.value?.snareReferenceMode);
    };
  }))).toBe('notes');
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  const before = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts);
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().referenceNoteCount)).toBe(32);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts)).toBeGreaterThan(before);

  await page.getByRole('button', { name: /Pause/ }).click();
  await page.waitForTimeout(100);
  const paused = await page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts);
  await page.keyboard.press('j');
  await page.waitForTimeout(150);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().snareStarts)).toBe(paused);

  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByLabel('Reference drum timing')).toHaveValue('notes');
});

test('loop and restart restart practice with the same loop settings', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 1',{exact:true}).check();
  await expect(page.getByText('1 selected · Practice', { exact: true })).toBeVisible();
  await page.getByLabel('Close bar selection').click();
  await selectLoops(page, '2');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  await expect(page.locator('.playhead-overlay')).toHaveClass(/visible/);
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.currentAudioBeat())).toBeGreaterThan(0.04);
  await page.keyboard.press('j');
  await expect(page.locator('.score-note[data-judgement]').first()).toBeAttached();
  await page.evaluate(() => {
    (window as any).__sawLoopFeedbackClear = false;
    const score = document.querySelector('#notation svg')!;
    const observer = new MutationObserver(() => {
      if (!score.querySelector('.score-note[data-judgement]')) {
        (window as any).__sawLoopFeedbackClear = true;
      }
    });
    observer.observe(score, { attributes: true, subtree: true });
    (window as any).__loopFeedbackObserver = observer;
  });
  await expect.poll(() => page.evaluate(() => (window as any).rudiment.audioDiagnostics().currentBeat)).toBeGreaterThan(4.1);
  await expect.poll(() => page.evaluate(() => (window as any).__sawLoopFeedbackClear)).toBe(true);
  await page.evaluate(() => (window as any).__loopFeedbackObserver.disconnect());
  await expect(page.locator('.unmatched-hit-marker')).toHaveCount(0);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('#loop-control-trigger')).toHaveText('1/2 LOOPS');
  await expect(page.locator('.feedback-strip')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('repeat-until-good setting persists and retries a failed bar', async ({ page }) => {
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  const repeatBar = page.getByLabel('Repeat bar until Good');
  await repeatBar.check();
  await page.getByLabel('Repeat tolerance').selectOption('strict');
  await expect(page.getByLabel('Repeat tolerance')).toHaveValue('strict');
  await page.getByLabel('Repeat tolerance').selectOption('standard');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
  await expect.poll(() => page.evaluate(() => new Promise<boolean | undefined>((resolve, reject) => {
    const request = indexedDB.open('rudiment');
    request.onerror = () => reject(request.error);
    request.onsuccess = () => {
      const get = request.result.transaction('settings').objectStore('settings').get('app');
      get.onerror = () => reject(get.error);
      get.onsuccess = () => resolve(get.result?.value?.repeatBarUntilGood);
    };
  }))).toBe(true);
  await page.evaluate(() => {
    let started = false;
    const label = document.querySelector('#bar-selection-current')!;
    new MutationObserver(() => {
      if (started || !label.textContent?.includes('TRY 2')) return;
      started = true;
      void (async () => {
        // The attempt label can update during Tone's scheduling look-ahead.
        // Strike on the actual audio-output timeline, not on that UI change.
        while (!Number.isFinite((window as any).rudiment.currentAudioBeat())
          || (window as any).rudiment.currentAudioBeat() < 0.04) {
          await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
        }
        const firstHit = performance.now();
        for (let index = 0; index < 8; index += 1) {
          const delay = Math.max(0, firstHit + index * 125 - performance.now());
          await new Promise(resolve => setTimeout(resolve, delay));
          window.dispatchEvent(new KeyboardEvent('keydown', { key: 'j', bubbles: true }));
        }
      })();
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();

  await expect(page.getByText(/BAR 1 \/ 4 · TRY 2/)).toBeVisible({ timeout: 4_000 });
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.getByRole('dialog', { name: 'Practice complete' })).toHaveCount(0);
  await expect(page.getByText(/BAR 2 \/ 4 · TRY 1/)).toBeVisible({ timeout: 3_000 });
  await page.getByRole('button', { name: /Restart/ }).click();

  await page.reload();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByLabel('Repeat bar until Good')).toBeChecked();
  await expect(page.getByLabel('Repeat tolerance')).toHaveValue('standard');
});

test('single-bar repetition preserves the visible score and reuses its SVG', async ({ page }) => {
  // The viewport must leave the notation panel shorter than the four engraved
  // systems so the camera actually scrolls to the selected bar: since issue
  // #214 removed the welcome banner the panel is taller, and at 720px height
  // the whole score fits without any scroll, which would make the viewport
  // preservation below trivially true.
  await page.setViewportSize({ width: 1280, height: 640 });
  await page.goto('/');
  await setTempo(page, '240');
  await page.getByLabel('Select bars').click();
  await page.getByLabel('Bar 3',{exact:true}).check();
  await page.getByLabel('Close bar selection').click();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Repeat bar until Good').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.evaluate(() => {
    const notation = document.querySelector<HTMLElement>('#notation')!;
    const originalSvg = notation.querySelector('svg')!;
    (window as any).__repeatViewport = { before: -1, after: -1, sameSvg: false, playheadBeat: -1 };
    const label = document.querySelector('#bar-selection-current')!;
    new MutationObserver(() => {
      if (!label.textContent?.includes('TRY 2') || (window as any).__repeatViewport.before >= 0) return;
      (window as any).__repeatViewport.before = notation.scrollTop;
      requestAnimationFrame(() => requestAnimationFrame(() => {
        (window as any).__repeatViewport.after = notation.scrollTop;
        (window as any).__repeatViewport.sameSvg = notation.querySelector('svg') === originalSvg;
        (window as any).__repeatViewport.playheadBeat = (window as any).rudiment.audioDiagnostics().currentBeat;
      }));
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });

  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByText(/BAR 3 \/ 4 · TRY 2/)).toBeVisible({ timeout: 4_000 });
  await expect.poll(() => page.evaluate(() => (window as any).__repeatViewport.after)).toBeGreaterThanOrEqual(0);
  const viewport = await page.evaluate(() => (window as any).__repeatViewport as { before: number; after: number; sameSvg: boolean; playheadBeat: number });
  expect(viewport.before).toBeGreaterThan(0);
  expect(Math.abs(viewport.after - viewport.before)).toBeLessThan(2);
  expect(viewport.sameSvg).toBe(true);
  expect(viewport.playheadBeat).toBeGreaterThanOrEqual(8);
  expect(viewport.playheadBeat).toBeLessThan(9);
  await page.getByRole('button', { name: /Restart/ }).click();
});

test('bar retries stay on tempo and pause/resume preserves position without scoring paused hits', async ({ page }) => {
  test.setTimeout(45_000);
  await page.goto('/');
  await setTempo(page, '72');
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByLabel('Repeat bar until Good').check();
  await page.getByRole('button', { name: 'Close settings' }).first().click();

  await page.evaluate(() => {
    (window as any).__attemptTimes = [];
    const label = document.querySelector('#bar-selection-current')!;
    new MutationObserver(() => {
      const match = label.textContent?.match(/TRY (\d+)/);
      if (match) (window as any).__attemptTimes.push({ attempt: Number(match[1]), at: performance.now() });
    }).observe(label, { childList: true, subtree: true, characterData: true });
  });
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByText(/BAR 1 \/ 4 · TRY 5/)).toBeVisible({ timeout: 20_000 });
  const attempts = await page.evaluate(() => (window as any).__attemptTimes as { attempt: number; at: number }[]);
  for (let attempt = 3; attempt <= 5; attempt += 1) {
    const previous = attempts.find(item => item.attempt === attempt - 1)!;
    const current = attempts.find(item => item.attempt === attempt)!;
    expect(current.at - previous.at).toBeGreaterThan(3_450);
    expect(current.at - previous.at).toBeLessThan(3_700);
  }

  const diagnostics = () => page.evaluate(() => (window as any).rudiment.audioDiagnostics());
  await expect.poll(() => diagnostics().then(value => value.currentBeat)).toBeGreaterThan(1);
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect(page.getByRole('button', { name: /Resume/ })).toBeVisible();
  const feedbackCount = await page.locator('.score-note[data-judgement]').count();
  const pausedBeat = await diagnostics().then(value => value.currentBeat);
  await page.waitForTimeout(200);
  expect((await diagnostics()).currentBeat).toBeCloseTo(pausedBeat, 2);
  await page.keyboard.press('j');
  await page.waitForTimeout(100);
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(feedbackCount);

  await page.getByRole('button', { name: /Resume/ }).click();
  await expect.poll(() => diagnostics().then(value => value.currentBeat)).toBeGreaterThanOrEqual(pausedBeat - 0.03);
  await expect.poll(() => diagnostics().then(value => value.currentBeat)).toBeGreaterThan(pausedBeat + 0.15);
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.score-note[data-judgement]')).toHaveCount(0);
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('the loop indicator counts passes through a repeated two-bar selection', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await setTempo(page, '240');
  await page.locator('.score-note[data-score-bar="0"]').first().click();
  await page.locator('.score-note[data-score-bar="1"]').first().click();
  await expect(page.locator('.score-bar-highlight.selected')).toHaveCount(2);
  const loopProgress = page.locator('#loop-control-trigger');
  const barLabel = page.locator('#bar-selection-current');
  await selectLoops(page, '4');
  // A fresh session with four configured repetitions starts at 1 / 4 while
  // the bar readout keeps its own bars convention.
  await expect(loopProgress).toHaveText('1/4 LOOPS');
  await expect(barLabel).toHaveText('BAR 1 / 4');
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(loopProgress).toHaveText('1/4 LOOPS');
  // The readout advances at the loop boundary, not on bar transitions: wait
  // for the second pass, then pause early inside it (beats 8-16 are pass 2).
  await expect(loopProgress).toHaveText('2/4 LOOPS', { timeout: 15_000 });
  await page.waitForFunction(() => {
    const beat = (window as any).rudiment.audioDiagnostics().currentBeat;
    return typeof beat === 'number' && beat >= 8.5 && beat < 14;
  }, null, { timeout: 15_000 });
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // The iteration is preserved while paused and across resume, while the bar
  // readout independently counts bars inside the pass.
  await expect(loopProgress).toHaveText('2/4 LOOPS');
  await expect(barLabel).toHaveText(/BAR [12] \/ 4/);
  await page.waitForTimeout(1_200);
  await expect(loopProgress).toHaveText('2/4 LOOPS');
  await page.getByRole('button', { name: /Resume/ }).click();
  await expect(loopProgress).toHaveText('2/4 LOOPS', { timeout: 7_000 });
  // The final configured pass reads 4 / 4.
  await expect(loopProgress).toHaveText('4/4 LOOPS', { timeout: 15_000 });
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // Restart immediately starts a fresh run at 1 / 4 with the same loop count.
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(loopProgress).toHaveText('1/4 LOOPS');
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await page.getByRole('button', { name: /Pause/ }).click();
});

test('the combined loop control counts endless passes with an infinite total', async ({ page }) => {
  test.setTimeout(90_000);
  await page.goto('/');
  await setTempo(page, '240');
  await selectLoops(page, '0');
  const loopProgress = page.locator('#loop-control-trigger');
  await expect(loopProgress).toHaveText('1/∞ LOOPS');
  await expect(page.locator('#loop-selection-popover')).toBeHidden();
  await page.getByRole('button', { name: /Start practice/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(loopProgress).toHaveText('1/∞ LOOPS');
  // The total stays ∞ while the one-based index keeps incrementing.
  await expect(loopProgress).toHaveText('2/∞ LOOPS', { timeout: 15_000 });
  await page.getByRole('button', { name: /Pause/ }).click();
  await expect.poll(() => page.evaluate(() => !(window as any).rudiment.audioDiagnostics().activeRun)).toBe(true);
  // The paused endless session keeps its iteration and the popover still
  // marks Infinite as the configured count.
  await expect(loopProgress).toHaveText('2/∞ LOOPS');
  await loopProgress.click();
  await expect(page.getByRole('dialog', { name: 'Loop count' })).toBeVisible();
  await expect(page.getByRole('button', { name: '∞ LOOPS', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await page.keyboard.press('Escape');
  await expect(page.locator('#loop-selection-popover')).toBeHidden();
});

// The score header holds the workspace action group (library, stats, settings)
// plus the musical view toggle (#100), and the metronome must never overlap any
// of them from the smallest phone width up to desktop.
test('score header actions fit and preserve control order at mobile and desktop widths', async ({ page }) => {
  const widths=[320,360,375,390,430,520,1440];
  await page.goto('/');
  await expect(page.locator('.topbar #midi-library-trigger, .topbar #stats-trigger, .topbar .settings-trigger')).toHaveCount(0);

  for(const width of widths){
    await page.setViewportSize({width,height:900});
    const layout=await page.locator('.score-meta').evaluate((meta,width)=>{
      const controls=[
        meta.querySelector<HTMLElement>('#view-toggle')!,
        meta.querySelector<HTMLElement>('#learning-paths-trigger')!,
        meta.querySelector<HTMLElement>('#midi-library-trigger')!,
        meta.querySelector<HTMLElement>('#stats-trigger')!,
        meta.querySelector<HTMLElement>('.settings-trigger')!,
      ].map(element=>element.getBoundingClientRect());
      const metronome=meta.querySelector<HTMLElement>('#visual-metronome')!.getBoundingClientRect();
      const bpmLabel=meta.querySelector<HTMLElement>('.visual-metronome-label')!;
      const bpmLabelBox=bpmLabel.getBoundingClientRect();
      const metaBox=meta.getBoundingClientRect();
      const overlaps=(a:DOMRect,b:DOMRect)=>a.left<b.right&&a.right>b.left&&a.top<b.bottom&&a.bottom>b.top;
      return {
        horizontalOverflow:document.documentElement.scrollWidth>width||document.body.scrollWidth>width,
        controlsFit:controls.every(box=>box.left>=metaBox.left&&box.right<=metaBox.right&&box.top>=metaBox.top&&box.bottom<=metaBox.bottom),
        controlsOverlap:controls.some((box,index)=>controls.slice(index+1).some(other=>overlaps(box,other))),
        order:controls.map(box=>box.left),
        centerYs:controls.map(box=>(box.top+box.bottom)/2),
        sizes:controls.map(box=>[box.width,box.height]),
        sourceOrder:[...meta.querySelectorAll('#midi-library-trigger,#learning-paths-trigger,#stats-trigger,.settings-trigger,#view-toggle')]
          .map(element=>element.getAttribute('aria-label')),
        separatedFromMetronome:Math.max(...controls.map(box=>box.right))<=metronome.left||metronome.right<=Math.min(...controls.map(box=>box.left)),
        bpmLabelVisible:bpmLabelBox.width>0&&bpmLabelBox.height>0,
        bpmLabelWithinMetronome:bpmLabelBox.left>=metronome.left&&bpmLabelBox.right<=metronome.right&&bpmLabelBox.top>=metronome.top&&bpmLabelBox.bottom<=metronome.bottom,
        bpmLabelText:bpmLabel.textContent,
      };
    },width);

    expect(layout.horizontalOverflow,`${width}px has horizontal overflow`).toBe(false);
    expect(layout.controlsFit,`${width}px clips a score header control`).toBe(true);
    expect(layout.controlsOverlap,`${width}px overlaps score header controls`).toBe(false);
    expect(layout.separatedFromMetronome,`${width}px overlaps the metronome`).toBe(true);
    // Issue 211: the current BPM must stay visible next to the metronome at
    // every supported width, including the compact mobile header.
    expect(layout.bpmLabelVisible,`${width}px hides the BPM label`).toBe(true);
    expect(layout.bpmLabelWithinMetronome,`${width}px misplaces the BPM label`).toBe(true);
    expect(layout.bpmLabelText,`${width}px loses the BPM value`).toMatch(/^\d+ BPM$/);
    expect(layout.sourceOrder).toEqual(['Switch to Highway','Learning Paths','MIDI library · 70 exercises','Stats','Open settings']);
    expect(layout.order,`${width}px changes score header control order`).toEqual([...layout.order].sort((a,b)=>a-b));
    expect(Math.max(...layout.centerYs)-Math.min(...layout.centerYs),`${width}px unnecessarily wraps score header controls`).toBeLessThanOrEqual(1);
    expect(layout.sizes,`${width}px resizes score header controls`).toEqual([[44,44],[44,44],[44,44],[44,44],[44,44]]);
  }
});

test('the compact mobile metronome keeps the BPM label live when the tempo changes', async ({ page }) => {
  // Issue 211: the stacked mobile BPM label reads the same shared tempo
  // signal, so stepping the tempo in the metronome pop-up must update it.
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  const bpmLabel = page.locator('.visual-metronome-label');
  await expect(bpmLabel).toBeVisible();
  await expect(bpmLabel).toHaveText('60 BPM');
  await page.getByRole('button', { name: 'Metronome settings, 60 BPM' }).click();
  await expect(page.getByRole('button', { name: 'Increase tempo by 1 BPM' })).toBeVisible();
  await page.getByRole('button', { name: 'Increase tempo by 1 BPM' }).click();
  await expect(bpmLabel).toHaveText('61 BPM');
  await expect(page.locator('#visual-metronome')).toHaveAttribute('aria-label', 'Metronome settings, 61 BPM');
});

test('permission denial and narrow layout remain usable', async ({ page }) => {
  await page.clock.install();
  await page.addInitScript(() => {
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => { throw new Error('Permission denied by user'); } });
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/');
  // A denied permission is a deliberate refusal: the app does not nag with
  // the startup setup page every session, but the setup stays available.
  await page.clock.fastForward(3_100);
  await expect(page.locator('#onboarding')).toBeHidden();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.locator('#onboarding .midi-state')).toContainText('MIDI error · Permission denied by user');
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(page.locator('#onboarding')).toBeVisible();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.getByRole('button',{name:'Connect / rescan MIDI'})).toHaveCount(0);
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Play snare hit' })).toHaveCount(0);
  await page.screenshot({ path: 'artifacts/narrow-practice.png', fullPage: true });
});

test('Pixel 8 Pro keeps practice controls on-screen in both orientations without permanent MIDI controls',async({page})=>{
  await page.setViewportSize({width:448,height:998});
  await page.goto('/');
  await expect(page.locator('.topbar .status-pill')).toHaveCount(0);
  const portraitFits=await page.evaluate(()=>({
    pageFits:document.documentElement.scrollHeight<=innerHeight&&document.body.scrollHeight<=innerHeight,
    controls:[...document.querySelectorAll('.score-card,.transport')].every(element=>{const box=element.getBoundingClientRect();return box.top>=0&&box.bottom<=innerHeight;}),
    horizontalFits:document.documentElement.scrollWidth<=innerWidth&&document.body.scrollWidth<=innerWidth,
  }));
  expect(portraitFits).toEqual({pageFits:true,controls:true,horizontalFits:true});

  await page.setViewportSize({width:998,height:448});
  await expect.poll(()=>page.locator('#notation svg').getAttribute('data-bars-per-line')).toBe('1');
  const layout=await page.evaluate(()=>({
    pageFits:document.documentElement.scrollHeight<=innerHeight&&document.body.scrollHeight<=innerHeight,
    controls:[...document.querySelectorAll('.score-card,.transport')].every(element=>{const box=element.getBoundingClientRect();return box.top>=0&&box.bottom<=innerHeight;}),
    horizontalFits:document.documentElement.scrollWidth<=innerWidth&&document.body.scrollWidth<=innerWidth,
  }));
  expect(layout).toEqual({pageFits:true,controls:true,horizontalFits:true});
  await expect(page.getByRole('button',{name:/Start practice/})).toBeVisible();
});

test('long scores scroll inside their panel while all practice controls remain on-screen',async({page})=>{
  await page.setViewportSize({width:1536,height:768});
  await page.goto('/');
  await page.evaluate(()=>{
    const hits=Array.from({length:320},(_,index)=>({beat:index,notation_beat:index,notation_duration_beats:1,instrument:'snare',articulation:'center',note:38,hand:index%2===0?'R':'L',accent:false}));
    (window as unknown as {rudiment:{renderScore(exercise:unknown):void}}).rudiment.renderScore({title:'Long MIDI',meter_numerator:4,meter_denominator:4,hits});
  });
  const layout=await page.evaluate(()=>({
    pageFits:document.documentElement.scrollHeight<=innerHeight&&document.body.scrollHeight<=innerHeight,
    controls:[...document.querySelectorAll('.score-card,.transport')].every(element=>{const box=element.getBoundingClientRect();return box.top>=0&&box.bottom<=innerHeight;}),
    scoreScrollsInternally:(document.querySelector('#notation') as HTMLElement).scrollHeight>(document.querySelector('#notation') as HTMLElement).clientHeight,
  }));
  expect(layout).toEqual({pageFits:true,controls:true,scoreScrollsInternally:true});
});

// Issue 248: Reset preserves the tempo the user is practising at, whether it
// was set manually or reached through adaptive training. Selecting a
// different exercise still applies that exercise's own BPM.
async function disableCountInForRestartTempo(page: Page) {
  await page.getByRole('button', { name: 'Open settings' }).click();
  await setCountIn(page, '0');
  await page.getByRole('button', { name: 'Close settings' }).first().click();
}

test('Restart after adaptive training keeps the adapted tempo (issue 248)', async ({ page }) => {
  test.setTimeout(150_000);
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountInForRestartTempo(page);

  // A fast tempo keeps each attempt short. The learning policy familiarises
  // first and then changes one difficulty dimension at a time, so wait for
  // the first applied tempo change instead of a policy-specific reduction.
  await setTempo(page, '240');

  // Run an adaptive session and let the engine lower the tempo: play nothing
  // so the assessment evidence drives a reduction.
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await page.locator('.start-button').click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect
    .poll(async () => page.locator('.visual-metronome-label').textContent(), {
      timeout: 120_000,
      intervals: [100],
    })
    .not.toBe('240 BPM');
  const adaptedTempo = await page.locator('.visual-metronome-label').textContent();
  expect(adaptedTempo).toMatch(/^\d+(?:\.\d+)? BPM$/);
  expect(Number.parseFloat(adaptedTempo!)).toBeLessThan(240);

  // Disabling adaptive training keeps the adapted tempo ...
  await page.getByRole('button', { name: 'Adaptive training' }).click();
  await expect(page.getByRole('button', { name: 'Adaptive training' })).toHaveAttribute('aria-pressed', 'false');
  await expect(page.locator('.visual-metronome-label')).toHaveText(adaptedTempo!);

  // ... and Reset keeps it too, instead of restoring the exercise's original
  // tempo while the next run starts.
  await page.getByRole('button', { name: /Restart/ }).click();
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
  await expect(page.locator('.visual-metronome-label')).toHaveText(adaptedTempo!);
});

test('Restart with Adaptive Mode already off keeps the tempo set before it (issue 248)', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('.visual-metronome-label')).toHaveText('60 BPM');
  await disableCountInForRestartTempo(page);

  // Each round sets a fresh tempo before Restart so the preserved value must
  // be the tempo the user practised at, not merely a stale label.
  for (const tempo of ['90', '75']) {
    await setTempo(page, tempo);
    await page.getByRole('button', { name: /Restart/ }).click();
    await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
    await expect(page.locator('.visual-metronome-label')).toHaveText(`${tempo} BPM`);
  }
});
