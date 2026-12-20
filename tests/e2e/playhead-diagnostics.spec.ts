// Split from rudiment.spec.ts by feature area (issue 461).
import { expandDiagnostics, test, expect, setCountIn } from './fixtures';
import { setTempo } from './rudiment-helpers';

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
