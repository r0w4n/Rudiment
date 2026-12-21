import { chromium } from 'playwright';
import { execFileSync, spawn } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { analyzeFrameSamples, estimateRefreshMs } from './frame-metrics.mjs';
import { verifyBuild } from '../qa/build-provenance.mjs';

const argument=(name,fallback)=>{const index=process.argv.indexOf(name);return index>=0?process.argv[index+1]:fallback;};
const flag=name=>process.argv.includes(name);
const tier=argument('--tier','fast');
const output=path.resolve(argument('--output',`performance-results/${tier}.json`));
const baseURL=argument('--base-url','http://127.0.0.1:4183');
const durationMs=Number(argument('--duration-ms',tier==='endurance'?'900000':'30000'));
const repeats=Number(argument('--repeats',tier==='fast'?'3':'1'));
const trace=flag('--trace');
const fixtureManifest=JSON.parse(await readFile('web/public/exercises/performance/manifest.json','utf8'));
const tierFixtures={fast:['small','medium'],full:['small','medium','large','extreme','dense'],endurance:['medium']};
if(!tierFixtures[tier])throw new Error(`Unknown tier: ${tier}`);
// Optional comma-separated subset for one focused workload (for example a
// dense-fixture Coach comparison) without running the whole tier. Gated runs
// keep their complete tier signature; a subset is diagnostic output only.
const requestedFixtures=argument('--fixtures',null);
const selectedFixtures=requestedFixtures?requestedFixtures.split(',').filter(Boolean):tierFixtures[tier];
for(const fixtureId of selectedFixtures)if(!tierFixtures[tier].includes(fixtureId))throw new Error(`Fixture ${fixtureId} is not part of tier ${tier}`);

const percentile=(values,p)=>{
  if(!values.length)return null;
  const sorted=[...values].sort((a,b)=>a-b),index=(sorted.length-1)*p,low=Math.floor(index),high=Math.ceil(index);
  return sorted[low]+(sorted[high]-sorted[low])*(index-low);
};
const summary=values=>({samples:values.length,p50:percentile(values,.5),p95:percentile(values,.95),p99:percentile(values,.99),max:values.length?Math.max(...values):null});
const sleep=milliseconds=>new Promise(resolve=>setTimeout(resolve,milliseconds));
const git=(...args)=>{try{return execFileSync('git',args,{encoding:'utf8'}).trim();}catch{return 'unknown';}};

async function waitForServer(url,timeout=15_000){
  const deadline=Date.now()+timeout;
  while(Date.now()<deadline){try{const response=await fetch(url);if(response.ok)return;}catch{}await sleep(150);}
  throw new Error(`Timed out waiting for ${url}`);
}

const server=spawn('python3',['-m','http.server','4183','--bind','127.0.0.1','--directory','dist'],{stdio:'ignore'});
try{await verifyBuild();}catch(error){server.kill('SIGTERM');throw new Error(`Performance measurement requires a verified production build: ${error.message}`,{cause:error});}
try{await waitForServer(baseURL);}catch(error){server.kill('SIGTERM');throw error;}

const browser=await chromium.launch({channel:'chrome',headless:true,args:['--enable-precise-memory-info']});
const browserVersion=browser.version();
const results=[];
const startedAt=new Date().toISOString();

async function createContext(label,{instrumented=true}={}){
  const context=await browser.newContext({viewport:{width:1440,height:900}});
  await context.addInitScript(instrumented => {
    // Instrumentation only when requested: the overhead comparison pass runs
    // the same scenario with performance counters disabled so instrumentation
    // cost can be measured against an uninstrumented baseline (#42).
    if(instrumented)window.__RUDIMENT_PERF__=true;
    // Measure the practice workspace directly: skip first-run onboarding (#34).
    localStorage.setItem('rudiment-onboarding-skipped','true');
    const input={
      id:'perf-kit',name:'Performance Kit',manufacturer:'Rudiment',type:'input',state:'connected',connection:'open',onmidimessage:null,onstatechange:null,
      open:async()=>input,close:async()=>input,addEventListener:()=>{},removeEventListener:()=>{},
      dispatch:(data,timestamp=performance.now())=>input.onmidimessage?.({data:new Uint8Array(data),timeStamp:timestamp}),
    };
    const access={inputs:new Map([[input.id,input]]),outputs:new Map(),sysexEnabled:false,onstatechange:null,addEventListener:()=>{},removeEventListener:()=>{}};
    Object.defineProperty(navigator,'requestMIDIAccess',{configurable:true,value:async()=>access});
    Object.defineProperty(navigator,'permissions',{configurable:true,value:{query:async()=>({state:'granted',onchange:null})}});
    Object.assign(window,{__rudimentPerfInput:input,__rudimentObserved:{longTasks:[],frames:[],eventToPaint:[],keyboardDispatch:[],frameSamples:[]}});
    if(instrumented){
      new PerformanceObserver(list=>{for(const entry of list.getEntries())window.__rudimentObserved.longTasks.push(entry.duration);}).observe({type:'longtask',buffered:true});
      // Pair every animation-frame interval with the playhead position the
      // presentation actually rendered and the transport position at the
      // audio output's current time. This reuses the harness's existing
      // frame recorder; it adds no scheduler and reads only diagnostics.
      let previous=performance.now();
      const frame=now=>{
        const observed=window.__rudimentObserved;observed.frames.push(now-previous);
        const raw=document.getElementById('playhead')?.dataset.beat;
        const beat=raw===undefined?null:Number(raw);
        const audioBeat=window.rudiment?.currentAudioBeat?.();
        observed.frameSamples.push({t:now,intervalMs:now-previous,beat:beat!==null&&Number.isFinite(beat)?beat:null,audioBeat:Number.isFinite(audioBeat)?audioBeat:null});
        previous=now;requestAnimationFrame(frame);
      };
      requestAnimationFrame(frame);
    }else{
      let previous=performance.now();
      const frame=now=>{window.__rudimentObserved.frames.push(now-previous);previous=now;requestAnimationFrame(frame);};
      requestAnimationFrame(frame);
    }
  },instrumented);
  if(trace)await context.tracing.start({screenshots:true,snapshots:true,sources:true,title:label});
  return context;
}

async function loadFixture(page,id){
  const fixture=fixtureManifest.fixtures[id],expectedOnsets=fixture.bars*4*fixture.subdivision;
  await page.evaluate(()=>{window.rudiment.resetPerformanceDiagnostics();window.__rudimentObserved.longTasks.length=0;window.__rudimentObserved.frames.length=0;window.__rudimentObserved.frameSamples.length=0;});
  const heapBefore=await page.evaluate(()=>performance.memory?.usedJSHeapSize??null);
  const started=await page.evaluate(()=>performance.now());
  await page.evaluate(({id,name})=>window.rudiment.loadBundledFromLibrary(`public/exercises/performance/${id}.mid`,name),{id,name:fixture.name});
  await page.waitForFunction(expected=>document.querySelectorAll('.score-note').length===expected,expectedOnsets,{timeout:id==='extreme'?180_000:90_000});
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
  const finished=await page.evaluate(()=>performance.now());
  const heapAfter=await page.evaluate(()=>performance.memory?.usedJSHeapSize??null);
  const observed=await page.evaluate(()=>window.__rudimentObserved);
  const diagnostics=await page.evaluate(()=>window.rudiment.performanceDiagnostics());
  return {
    fixture:{...fixture,id,expectedOnsets},
    measurements:{
      import_to_render_ms:[finished-started],
      notation_render_ms:diagnostics.notation_render_ms??[],
      long_task_ms:observed.longTasks,
      frame_interval_ms:observed.frames.filter(value=>value<1000),
      heap_growth_bytes:heapBefore===null||heapAfter===null?[]:[heapAfter-heapBefore],
    },
  };
}

async function configurePractice(page){
  // Issue 297: count-in lives in the contextual metronome popover, not the
  // global Settings drawer. Set it through the same control the UI exposes.
  await page.locator('#metronome-popover .metronome-count-in select').evaluate(select=>{
    select.value='0';
    select.dispatchEvent(new Event('change',{bubbles:true}));
  });
  await page.getByRole('button',{name:/Start practice/}).click();
  await page.getByRole('button',{name:/Pause/}).waitFor({timeout:15_000});
  await page.waitForFunction(()=>window.rudiment.audioDiagnostics().activeRun,null,{timeout:15_000});
  // "starting" precedes Tone's scheduled audio onset by its look-ahead.
  // Measure hits only after the output-time transport is actually moving.
  await page.waitForFunction(()=>window.rudiment.currentAudioBeat()>0.05,null,{timeout:15_000});
  await page.waitForFunction(()=>typeof window.__rudimentPerfInput.onmidimessage==='function',null,{timeout:15_000});
}

async function measurePaintLatency(page,dispatch){
  // Relabelled for #42: the MutationObserver resolves *before* paint, so this
  // measures input-to-DOM-mutation (or the 250 ms cap when no mutation occurs),
  // not paint or compositor presentation time. The resolution path is
  // reported so timeout-inflated samples cannot masquerade as mutation latency.
  return page.evaluate(async ({dispatch})=>{
    const root=document.querySelector('#notation'),input=window.__rudimentPerfInput;
    return new Promise(resolve=>{
      const start=performance.now();let settled=false;
      const finish=via=>{if(settled)return;settled=true;observer.disconnect();resolve({ms:performance.now()-start,via});};
      const observer=new MutationObserver(()=>finish('mutation'));observer.observe(root,{subtree:true,childList:true,attributes:true,attributeFilter:['data-judgement']});
      if(dispatch==='midi')input.dispatch([0x99,38,96]);
      else window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',code:'KeyJ',bubbles:true}));
      setTimeout(()=>finish('timeout'),250);
    });
  },{dispatch});
}

async function sampleSteadyWindow(page,channel,{midi=false,durationMs=2500}={}){
  await page.evaluate(()=>{window.rudiment.resetPerformanceDiagnostics();window.__rudimentObserved.frames.length=0;window.__rudimentObserved.frameSamples.length=0;});
  if(midi)await page.evaluate(()=>{window.__steadyMidiTimer=setInterval(()=>window.__rudimentPerfInput.dispatch([0x99,38,96]),200);});
  await page.waitForTimeout(durationMs);
  if(midi)await page.evaluate(()=>clearInterval(window.__steadyMidiTimer));
  const collected=await page.evaluate(()=>({
    frameSamples:[...window.__rudimentObserved.frameSamples],
    frames:[...window.__rudimentObserved.frames],
    metronomeClick:window.rudiment.audioDiagnostics().runMetronome===true,
    instrumented:window.__RUDIMENT_PERF__===true,
  }));
  const analysis=analyzeFrameSamples(collected.frameSamples);
  return {channel,durationMs,midi,metronomeClick:collected.metronomeClick,instrumented:collected.instrumented,
    refreshMs:analysis.refreshMs,pacing:analysis.pacing,missed:analysis.missed,
    positionResidual:{...analysis.positionResidual,unit:'beats'},flags:analysis.flags,
    samples:collected.frameSamples};
}

async function runInteractions(page,fixtureId){
  await configurePractice(page);
  // Steady-playback presentation matrix (#42): paired frame/position samples
  // under undisturbed playback. Channels isolate the reported iPad symptom
  // (notation with visual metronome and click), MIDI input load, and use
  // Highway as the comparison renderer.
  const steady=[await sampleSteadyWindow(page,'notation_metronome'),await sampleSteadyWindow(page,'notation_midi',{midi:true})];
  await page.evaluate(()=>window.rudiment.resetPerformanceDiagnostics());
  const midiPaint=[],midiMutation=[],keyboardPaint=[],keyboardMutation=[];
  let midiMutationTimeouts=0,keyboardMutationTimeouts=0;
  for(let index=0;index<12;index++){const sample=await measurePaintLatency(page,'midi');midiPaint.push(sample.ms);if(sample.via==='mutation')midiMutation.push(sample.ms);else midiMutationTimeouts++;}
  for(let index=0;index<12;index++){const sample=await measurePaintLatency(page,'keyboard');keyboardPaint.push(sample.ms);if(sample.via==='mutation')keyboardMutation.push(sample.ms);else keyboardMutationTimeouts++;}
  await page.evaluate(()=>{for(let index=0;index<250;index++)window.__rudimentPerfInput.dispatch([0x99,index%9===0?36:38,40+index%88]);});
  await page.waitForTimeout(150);
  const scroll=await page.evaluate(()=>{
    const values=[];for(let index=0;index<120;index++){const start=performance.now();window.rudiment.scrollScoreToBeat((index*17)%480);values.push(performance.now()-start);}return values;
  });
  const transition=[];
  for(const name of [/Pause/,/Resume/,/Pause/,/Restart/]){
    const start=Date.now();await page.getByRole('button',{name}).click();transition.push(Date.now()-start);
  }
  // Restart now begins a new run immediately; pause it so the following
  // modal and bar-selection measurements start from the same idle state.
  await page.getByRole('button',{name:/Pause/}).click();
  const modal=[];
  for(let index=0;index<4;index++){
    let start=Date.now();await page.getByRole('button',{name:'Stats'}).click();await page.getByRole('dialog',{name:'Performance history'}).waitFor();modal.push(Date.now()-start);
    start=Date.now();await page.keyboard.press('Escape');await page.getByRole('dialog',{name:'Performance history'}).waitFor({state:'hidden'});modal.push(Date.now()-start);
  }
  const diagnostics=await page.evaluate(()=>window.rudiment.performanceDiagnostics());
  const observed=await page.evaluate(()=>window.__rudimentObserved);
  // Keep the existing gated measurements unchanged; record the new selected-
  // bar workload separately until a comparable baseline has been collected.
  await page.getByLabel('Select bars').click();
  for(const bar of [2,3,5])await page.getByLabel(`Bar ${bar}`,{exact:true}).check();
  await page.getByLabel('Close bar selection').click();
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('button',{name:'2 LOOPS',exact:true}).click();
  const selectionStart=Date.now();
  await page.getByRole('button',{name:/Start selected bars/}).click();
  await page.waitForFunction(()=>document.querySelector('#playhead')?.getAttribute('data-bar')==='4',null,{timeout:20_000});
  const noncontiguous={bars:[2,3,5],jumpResponseMs:Date.now()-selectionStart};
  await page.getByRole('button',{name:/Restart/}).click();
  await page.getByRole('button',{name:/Pause/}).click();
  // Measure the actual SVG renderer separately from notation and controller.
  // The display toggle lives in the score header (#100); switching views no
  // longer pauses practice, so the explicit Pause above keeps holding.
  await page.locator('#view-toggle').click();
  await page.locator('#highway svg, #highway-error:not(.hidden)').first().waitFor();
  let highway;
  if(await page.locator('#highway-error').isVisible()){
    highway={unsupported:await page.locator('#highway-error').innerText()};
  }else{
    await page.evaluate(()=>window.rudiment.resetPerformanceDiagnostics());
    await page.getByRole('button',{name:/Resume/}).click();
    await page.waitForTimeout(3000);
    const samples=await page.evaluate(()=>window.rudiment.performanceDiagnostics().highway_render_ms??[]);
    highway={renderer_update_ms:summary(samples)};
    await page.getByRole('button',{name:/Restart/}).click();
    if(!highway.unsupported)steady.push(await sampleSteadyWindow(page,'highway_midi',{midi:true}));
    // The display toggle persists; restore notation for later scenarios.
    await page.locator('#view-toggle').click();
  }
  return {fixtureId,noncontiguous,highway,steady,mutationLatency:{
    midi:{mutations:midiMutation.length,timeouts:midiMutationTimeouts},
    keyboard:{mutations:keyboardMutation.length,timeouts:keyboardMutationTimeouts},
  },measurements:{
    midi_event_to_paint_ms:midiPaint,keyboard_event_to_paint_ms:keyboardPaint,scroll_call_ms:scroll,
    midi_event_to_mutation_ms:midiMutation,keyboard_event_to_mutation_ms:keyboardMutation,
    transition_response_ms:transition,modal_response_ms:modal,midi_callback_ms:diagnostics.midi_callback_ms??[],
    score_update_ms:diagnostics.score_update_ms??[],feedback_paint_work_ms:diagnostics.feedback_paint_work_ms??[],
    audio_scheduling_ms:diagnostics.audio_scheduling_ms??[],animation_frame_interval_ms:diagnostics.animation_frame_interval_ms??[],
    long_task_ms:observed.longTasks,
  }};
}

// Coach cue overhead (issue 533): the same dense 240 BPM workload with Coach
// off and on, driving deliberately late hits so the hysteretic cue path is
// exercised. Each hit waits for its own mutation (or a timeout), so a sparse
// result cannot be charged to the following hit, and every pass restarts the
// exercise so the trend starts clean instead of inheriting the previous pass.
// It records the per-hit mutation latency, callback pacing, Long Tasks, cue
// transitions and the final cue; it is a diagnostic comparison like the
// highway renderer, not a new gated baseline.
async function setCoach(page,coach){
  const button=page.getByRole('button',{name:'Adaptive training'});
  const pressed=(await button.getAttribute('aria-pressed'))==='true';
  if(pressed!==coach)await button.click();
}

async function driveCoachPass(page,coach){
  // Both passes run the same ordinary-practice exercise. Restarting while
  // Coach is on can launch an adaptive session that picks a different tempo or
  // bar scope, which would swamp the cue cost being measured, so turn Coach
  // off before the restart and switch it back on only once the run is paused.
  await setCoach(page,false);
  const restart=page.getByRole('button',{name:/Restart/});
  if(await restart.isVisible().catch(()=>false))await restart.click();
  else if(!(await page.getByRole('button',{name:/Pause/}).isVisible().catch(()=>false))){
    const resume=page.getByRole('button',{name:/Resume|Start practice/}).first();
    if(await resume.isVisible().catch(()=>false))await resume.click();
  }
  await page.waitForFunction(()=>window.rudiment?.currentAudioBeat?.()>0.05,null,{timeout:15_000}).catch(()=>{});
  // Pause, switch Coach, resume: the pause boundary resets the trend and cue,
  // so the only difference between the two passes is the overlay itself.
  const pause=page.getByRole('button',{name:/Pause/});
  if(await pause.isVisible().catch(()=>false))await pause.click();
  await setCoach(page,coach);
  const resume=page.getByRole('button',{name:/Resume/}).first();
  if(await resume.isVisible().catch(()=>false))await resume.click();
  await page.waitForFunction(()=>window.rudiment?.currentAudioBeat?.()>0.05,null,{timeout:15_000}).catch(()=>{});
  const sample=await page.evaluate(async ()=>{
    const app=window.rudiment;
    window.rudiment.resetPerformanceDiagnostics();
    const observed=window.__rudimentObserved;
    observed.longTasks.length=0;observed.frames.length=0;observed.frameSamples.length=0;
    const root=document.querySelector('#notation'),cueElement=document.querySelector('.coach-cue');
    const cueTransitions=[];
    const cueObserver=new MutationObserver(()=>cueTransitions.push(cueElement.dataset.cue));
    if(cueElement)cueObserver.observe(cueElement,{attributes:true,attributeFilter:['data-cue']});
    const bpm=app.audioDiagnostics().transportBpm||240,beatMs=60000/bpm;
    const raf=()=>new Promise(resolve=>requestAnimationFrame(resolve));
    let beat=Math.ceil(app.currentAudioBeat())+1,hitsDriven=0;
    const mutationLatencyMs=[],mutationTimeouts=[];
    const deadline=performance.now()+20_000;
    for(let index=0;index<16&&performance.now()<deadline;index++){
      const target=beat+28/beatMs;
      while(app.currentAudioBeat()<target&&performance.now()<deadline)await raf();
      if(performance.now()>=deadline)break;
      const latency=await new Promise(resolve=>{
        const start=performance.now();let settled=false;
        const finish=value=>{if(settled)return;settled=true;observer.disconnect();resolve(value);};
        const observer=new MutationObserver(()=>finish(performance.now()-start));
        observer.observe(root,{subtree:true,childList:true,attributes:true,attributeFilter:['data-judgement']});
        const input=window.__rudimentPerfInput;
        if(input?.dispatch)input.dispatch([0x99,38,96]);
        else window.dispatchEvent(new KeyboardEvent('keydown',{key:'j',bubbles:true}));
        setTimeout(()=>finish(null),250);
      });
      if(latency===null)mutationTimeouts.push(index);else mutationLatencyMs.push(latency);
      hitsDriven+=1;
      await new Promise(resolve=>setTimeout(resolve,0));
      beat+=1;
    }
    cueObserver.disconnect();
    await new Promise(resolve=>setTimeout(resolve,300));
    const diagnostics=app.performanceDiagnostics?.()??{};
    return {hitsDriven,mutationLatencyMs,mutationTimeouts,cueTransitions,cue:cueElement?.dataset.cue??null,frameIntervalMs:observed.frames.filter(value=>value<1000),longTaskMs:[...observed.longTasks],midiCallbackMs:diagnostics.midi_callback_ms??[],scoreUpdateMs:diagnostics.score_update_ms??[]};
  });
  return {coach,cue:sample.cue,cueTransitions:sample.cueTransitions,hitsDriven:sample.hitsDriven,mutationLatency:summary(sample.mutationLatencyMs),mutationTimeouts:sample.mutationTimeouts.length,frameInterval:summary(sample.frameIntervalMs),longTask:summary(sample.longTaskMs),midiCallback:summary(sample.midiCallbackMs),scoreUpdate:summary(sample.scoreUpdateMs)};
}

async function measureCoachCue(page){
  const off=await driveCoachPass(page,false);
  const on=await driveCoachPass(page,true);
  await driveCoachPass(page,false);
  const delta=(a,b)=>a===null||b===null?null:b-a;
  return {off,on,delta:{mutationLatencyP95Ms:delta(off.mutationLatency.p95,on.mutationLatency.p95),frameIntervalP95Ms:delta(off.frameInterval.p95,on.frameInterval.p95),longTaskP95Ms:delta(off.longTask.p95,on.longTask.p95),midiCallbackP95Ms:delta(off.midiCallback.p95,on.midiCallback.p95),scoreUpdateP95Ms:delta(off.scoreUpdate.p95,on.scoreUpdate.p95)},note:'Dense 240 BPM workload with deliberately late hits, each awaited to its own mutation or a 250 ms timeout. Every pass restarts the exercise. The dense eight-per-beat onset grid at 240 BPM keeps the nearest-note signed error inside half an onset (about 15 ms), so the cue can stay neutral here; cueTransitions records whether it actually changed. Mutation latency is event-to-DOM-mutation, not paint.'};
}

// Instrumentation-overhead comparison (#42): the identical steady-playback
// scenario with performance counters on versus off. Positions and diagnostics
// recording only exist in the instrumented context, so the comparison bounds
// callback pacing; presented pixels are unobservable in both contexts.
async function measureInstrumentationOverhead(fixtureId){
  const comparison={};
  for(const instrumented of [true,false]){
    const context=await createContext(`overhead-${instrumented?'instrumented':'uninstrumented'}`,{instrumented});
    const page=await context.newPage();
    try{
      await page.goto(baseURL,{waitUntil:'networkidle'});
      await page.locator('.score-note').first().waitFor();
      await loadFixture(page,fixtureId);
      await configurePractice(page);
      comparison[instrumented?'instrumented':'uninstrumented']=await sampleSteadyWindow(page,'overhead_midi',{midi:true});
    }finally{await context.close();}
  }
  return {fixtureId,overhead:{
    instrumented:comparison.instrumented,
    uninstrumented:{...comparison.uninstrumented,positionResidual:null,flags:null},
    pacingP95DeltaMs:(comparison.instrumented.pacing.p95??0)-(comparison.uninstrumented.pacing.p95??0),
    note:'Instrumented runs record data-beat, diagnostics and frame samples; the uninstrumented context disables all of them. Pacing is callback-regularity only.',
  }};
}

async function runEndurance(page){
  await page.locator('#loop-control-trigger').click();
  await page.getByRole('button',{name:'∞ LOOPS',exact:true}).click();
  await configurePractice(page);
  const samples=[];const deadline=Date.now()+durationMs;let cycle=0;
  while(Date.now()<deadline){
    await page.evaluate(()=>{for(let index=0;index<64;index++)window.__rudimentPerfInput.dispatch([0x99,38,96]);});
    if(cycle%5===0){
      const pause=page.getByRole('button',{name:/Pause/});
      try{await pause.click();}
      catch(error){
        const state=await page.evaluate(()=>({diagnostics:window.rudiment.audioDiagnostics(),error:document.querySelector('.error-row:not(.hidden)')?.textContent?.trim()||null,controls:Array.from(document.querySelectorAll('button')).map(button=>button.textContent?.trim()).filter(Boolean)}));
        throw new Error(`Endurance lifecycle failed at cycle ${cycle}: ${JSON.stringify(state)}`,{cause:error});
      }
      await page.getByRole('button',{name:/Resume/}).click();
    }
    samples.push(await page.evaluate(()=>({time:performance.now(),heap:performance.memory?.usedJSHeapSize??null,notes:document.querySelectorAll('.score-note').length,markers:document.querySelectorAll('.unmatched-hit-marker').length,audio:window.rudiment.audioDiagnostics()})));
    cycle++;await page.waitForTimeout(1000);
  }
  await page.getByRole('button',{name:/Restart/}).click();
  await page.getByRole('button',{name:/Pause/}).click();
  await page.waitForTimeout(3000);
  const afterStop=await page.evaluate(()=>({time:performance.now(),heap:performance.memory?.usedJSHeapSize??null,notes:document.querySelectorAll('.score-note').length,markers:document.querySelectorAll('.unmatched-hit-marker').length,audio:window.rudiment.audioDiagnostics()}));
  return {durationMs,samples,afterStop};
}

try{
  for(const fixtureId of selectedFixtures){
    for(let repeat=0;repeat<repeats;repeat++){
      const context=await createContext(`${tier}-${fixtureId}-${repeat+1}`),page=await context.newPage();
      await page.goto(baseURL,{waitUntil:'networkidle'});await page.locator('.score-note').first().waitFor();
      const identity=await page.evaluate(()=>({userAgent:navigator.userAgent,devicePixelRatio:window.devicePixelRatio||null,hardwareConcurrency:navigator.hardwareConcurrency??null,screen:{width:screen?.width??null,height:screen?.height??null},bridgeBuild:window.rudiment?.bridgeBuild?.()??null,diagnosticFlags:window.rudiment?.diagnosticsSnapshot?.()??null}));
      const loaded=await loadFixture(page,fixtureId);loaded.repeat=repeat+1;loaded.deviceIdentity=identity;results.push(loaded);
      if((tier==='fast'&&fixtureId==='medium'&&repeat===0)||(tier==='full'&&['large','extreme','dense'].includes(fixtureId))){
        const interactions=await runInteractions(page,fixtureId);interactions.deviceIdentity=identity;
        if(tier==='full'&&fixtureId==='dense')interactions.coachCue=await measureCoachCue(page);
        // The overhead comparison rides on the interactions scenario instead of
        // being its own top-level scenario: compare.mjs enforces that the
        // scenario list matches the baseline workload signature, and an extra
        // scenario would fail every enforced run (#42).
        if(tier==='fast'&&fixtureId==='medium'&&repeat===0)interactions.overhead=(await measureInstrumentationOverhead(fixtureId)).overhead;
        results.push(interactions);
      }
      if(tier==='endurance'){results.push({fixtureId,endurance:await runEndurance(page)});}
      if(trace){await mkdir(path.dirname(output),{recursive:true});await context.tracing.stop({path:path.join(path.dirname(output),`${tier}-${fixtureId}-${repeat+1}.zip`)});}
      await context.close();
    }
  }
}finally{await browser.close();server.kill('SIGTERM');}

const metrics={};
for(const result of results)for(const [name,values] of Object.entries(result.measurements??{})){metrics[name]??=[];metrics[name].push(...values);}
const report={
  schemaVersion:1,label:argument('--label',tier),tier,startedAt,finishedAt:new Date().toISOString(),
  methodology:{observed:'Browser Performance API, Long Tasks API, requestAnimationFrame, synchronous callback timings, DOM mutation latency and Chromium precise heap size. Steady-playback channels pair animation-frame intervals with the rendered playhead position and the Tone.Transport position at the audio output time; pacing is analysed relative to the measured refresh median, with missed-frame clusters and trajectory residuals.',
    latencySemantics:'Distinct latency kinds are reported separately: event-to-DOM-mutation (MutationObserver, pre-paint; the legacy *_event_to_paint_ms keys retain the old mutation-or-250 ms-timeout measurement for budget continuity, with the timeout share in scenario mutationLatency), animation-frame callback timing, and renderer work times. Compositor paint/presentation and input-to-visible latency are NOT measured: headless Chromium exposes no presented-pixel telemetry, so those are reported as unsupported rather than estimated from callback regularity (#42).',
    estimated:'Dropped-frame counts are estimated from animation-frame intervals beyond 1.5x the measured refresh median (fallback 16.7 ms), which no longer counts ordinary fractional refresh jitter as dropped frames; this is still an estimate, not compositor telemetry. Audio output and USB/driver latency are not measured. Frame pacing does not establish presented-frame smoothness on physical devices.',
    repeats,durationMs:tier==='endurance'?durationMs:null},
  environment:{platform:process.platform,release:os.release(),arch:os.arch(),cpus:os.cpus().length,cpuModel:os.cpus()[0]?.model?.trim()??null,node:process.version,browser:{channel:'chrome',version:browserVersion},commit:git('rev-parse','HEAD'),dirty:Boolean(git('status','--porcelain'))},
  scenarios:results,
  metrics:Object.fromEntries(Object.entries(metrics).map(([name,values])=>[name,{...summary(values),values}])),
};
const intervals=metrics.frame_interval_ms??[];
const estimatedRefresh=estimateRefreshMs(intervals);
report.metrics.estimated_dropped_frames={samples:intervals.length,count:intervals.filter(value=>estimatedRefresh?value>1.5*estimatedRefresh:value>16.7).length,estimatedRefreshMs:estimatedRefresh,method:'Frame intervals beyond 1.5x the measured refresh median (fallback 16.7 ms when refresh is unmeasurable); an estimate, not compositor telemetry.'};
const steadyChannels=report.scenarios.flatMap(scenario=>scenario.steady??[]);
if(steadyChannels.length){
  report.steadyPlayback={methodology:'Paired animation-frame interval / rendered playhead position / transport-at-output-time samples during undisturbed playback, analysed refresh-relative with missed-frame clusters and trajectory residuals (scripts/performance/frame-metrics.mjs). Callback regularity is not presented-pixel smoothness; no presented-pixel telemetry is available headless.',
    channels:steadyChannels.map(entry=>({channel:entry.channel,metronomeClick:entry.metronomeClick,instrumented:entry.instrumented,refreshMs:entry.refreshMs,pacingP95:entry.pacing.p95,missedFrames:entry.missed.frames,missedClusters:entry.missed.clusters.length,maxPositionResidualDelta:entry.positionResidual.maxAbsDelta,flags:entry.flags}))};
}
const overheadScenarios=report.scenarios.filter(scenario=>scenario.overhead);
if(overheadScenarios.length)report.instrumentationOverhead=overheadScenarios.map(scenario=>({fixtureId:scenario.fixtureId,pacingP95DeltaMs:scenario.overhead.pacingP95DeltaMs,note:scenario.overhead.note}));
// Explicit unsupported-measurement disclosure (#42).
report.unsupported={paint_presentation_latency:'Not measured: headless Chromium provides no compositor presented-pixel or GPU frame telemetry.',input_to_visible_latency:'Not measured: requires the same presentation telemetry; event-to-mutation is the closest supported proxy and is reported separately.'};
await mkdir(path.dirname(output),{recursive:true});await writeFile(output,`${JSON.stringify(report,null,2)}\n`);
console.log(`Performance report: ${output}`);
for(const [name,metric] of Object.entries(report.metrics))if('p95'in metric)console.log(`${name}: p95=${metric.p95?.toFixed?.(2)??'n/a'}${name.endsWith('_bytes')?' bytes':' ms'}, n=${metric.samples}`);
