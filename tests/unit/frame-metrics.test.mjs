import assert from 'node:assert/strict';
import { test } from 'node:test';
import { analyzeFrameSamples, estimateRefreshMs, missedFrameClusters, positionResiduals } from '../../scripts/performance/frame-metrics.mjs';

// Build a paired-sample window at ~60 Hz. `beat` tracks `audioBeat` with the
// fixed one-sample skew a real harness sees between the transport clock and
// the rendered playhead position.
function steadyWindow({frames=60,refresh=16.7,jitter=0.8,audioStart=4,beatStart=3.9,skew=0.1,step=null}={}){
  const samples=[];let audio=audioStart,beat=beatStart;
  for(let index=0;index<frames;index++){
    const interval=refresh+jitter*Math.sin(index*.7);
    audio+=step??interval/60000*1.5;
    beat=audio-skew;
    samples.push({t:index*refresh,intervalMs:interval,beat,audioBeat:audio});
  }
  return samples;
}

test('normal refresh jitter is not flagged and pacing is refresh-relative',()=>{
  // Fractional 60 Hz intervals that the old >16.7 ms estimate misclassified.
  const intervals=[16.1,16.9,16.6,17.1,16.4,16.8,16.5,17.0,16.6,16.7,16.3,16.9];
  const measured=estimateRefreshMs(intervals);
  assert.ok(measured>16.4&&measured<16.9,`refresh median ${measured}`);
  assert.deepEqual(missedFrameClusters(intervals,estimateRefreshMs(intervals)),[]);
  const analysis=analyzeFrameSamples(steadyWindow());
  assert.equal(analysis.flags.missedFrameFault,false);
  assert.equal(analysis.flags.positionFault,false);
  assert.ok(Math.abs(analysis.refreshMs-16.7)<.2);
  assert.ok(analysis.pacing.p95<1.2);
  assert.ok(analysis.missed.frames===0);
});

test('injected missed frames are detected without a position fault',()=>{
  const samples=steadyWindow();
  // Triple-skipped callback: transport keeps advancing, rendered beat tracks it.
  for(let index=20;index<=22;index++){samples[index].intervalMs=50.1;const delta=samples[index].t-samples[index-1].t;samples[index].audioBeat=samples[index-1].audioBeat+delta/60000*1.5;samples[index].beat=samples[index].audioBeat-.1;}
  const analysis=analyzeFrameSamples(samples);
  assert.equal(analysis.flags.missedFrameFault,true);
  assert.equal(analysis.missed.clusters.length,1);
  assert.equal(analysis.missed.clusters[0].startIndex,20);
  assert.ok(analysis.missed.clusters[0].missedFrames>=2);
  assert.equal(analysis.flags.positionFault,false);
});

test('an injected position discontinuity is detected without missed frames',()=>{
  const samples=steadyWindow();
  // Seek: the rendered beat jumps a full bar while pacing stays regular.
  for(let index=30;index<samples.length;index++)samples[index].beat+=1;
  const analysis=analyzeFrameSamples(samples);
  assert.equal(analysis.flags.positionFault,true);
  assert.ok(analysis.positionResidual.jumps>0);
  assert.equal(analysis.flags.missedFrameFault,false);
  assert.equal(analysis.missed.frames,0);
});

test('repeatedly late playhead updates are detected as a stall',()=>{
  const samples=steadyWindow();
  // Late paint: the rendered position stops advancing for several frames and
  // then catches up; callback intervals stay regular throughout.
  const frozen=samples[30].beat;
  for(let index=31;index<=34;index++)samples[index].beat=frozen;
  for(let index=35;index<samples.length;index++)samples[index].beat=samples[index].audioBeat-.1;
  const analysis=analyzeFrameSamples(samples);
  assert.equal(analysis.flags.positionFault,true);
  assert.ok(analysis.positionResidual.stallFrames>0);
  assert.equal(analysis.flags.missedFrameFault,false);
});

test('windows without usable positions degrade to pacing only',()=>{
  const analysis=analyzeFrameSamples([{intervalMs:16.7},{intervalMs:16.6},{intervalMs:16.8}]);
  assert.equal(analysis.refreshMs,null);
  assert.equal(analysis.flags.missedFrameFault,false);
  assert.equal(analysis.flags.positionFault,false);
  assert.deepEqual(analysis.positionResidual.deltas,{samples:0,p50:null,p95:null,p99:null,max:null});
  assert.doesNotThrow(()=>analyzeFrameSamples([]));
  assert.doesNotThrow(()=>analyzeFrameSamples(null));
});

test('positionResiduals isolate constant clock skew',()=>{
  const {residuals}=positionResiduals(steadyWindow());
  assert.ok(residuals.length>0);
  assert.ok(Math.max(...residuals)-Math.min(...residuals)<1e-9);
});
