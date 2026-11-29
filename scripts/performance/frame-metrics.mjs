// Frame-pacing analysis for steady-playback presentation measurements.
//
// Pure functions over paired samples recorded by the performance harness's
// existing animation-frame recorder (see scripts/performance/run.mjs). No DOM,
// Tone or application state is touched here, so the analysis can be unit
// tested against injected faults without a browser.
//
// Sample shape: {t, intervalMs, beat, audioBeat}
// - intervalMs: time since the previous animation-frame callback.
// - beat: the playhead position the presentation actually rendered
//   (#playhead[data-beat], recorded when performance counters are enabled).
// - audioBeat: the authoritative Tone.Transport position at the audio output's
//   current time at the same sample.
//
// Important semantic boundary: animation-frame callback regularity is *not*
// presented-pixel smoothness. These metrics isolate callback pacing, missed
// callback opportunities and playhead-trajectory continuity; compositor
// presentation telemetry is not available to the harness (see PERFORMANCE.md).

const DEFAULT_REFRESH_BAND=[2,50];
const MIN_REFRESH_SAMPLES=8;
// An interval beyond 1.5 refreshes spans at least two compositor opportunities.
// Ordinary fractional 60 Hz jitter (roughly 15.9-17.5 ms around a 16.7 ms
// refresh) stays below this and must not be counted as missed frames.
const MISSED_RATIO=1.5;
// Consecutive frames whose playhead lags the transport by a fraction of the
// ordinary per-frame advance before a stall is declared.
const STALL_RATIO=.25;
const STALL_FRAMES=3;
// A single residual step far beyond ordinary per-frame advance (seek, late
// position update or dropped presentation update).
const JUMP_RATIO=4;

const finite=value=>Number.isFinite(value);
export const median=values=>{if(!values.length)return null;const sorted=[...values].sort((a,b)=>a-b);const middle=sorted.length>>1;return sorted.length%2?sorted[middle]:(sorted[middle-1]+sorted[middle])/2;};

const percentile=(values,p)=>{
  if(!values.length)return null;
  const sorted=[...values].sort((a,b)=>a-b),index=(sorted.length-1)*p,low=Math.floor(index),high=Math.ceil(index);
  return sorted[low]+(sorted[high]-sorted[low])*(index-low);
};
const summary=values=>({samples:values.length,p50:percentile(values,.5),p95:percentile(values,.95),p99:percentile(values,.99),max:values.length?Math.max(...values):null});

// Median interval inside the plausible refresh band. Hardware refresh periods
// vary (60/90/120 Hz plus timer coalescing), so pacing must be measured
// relative to the observed refresh, never a hardcoded 16.7 ms.
export function estimateRefreshMs(intervals,{band=DEFAULT_REFRESH_BAND}={}){
  const plausible=(intervals??[]).filter(value=>finite(value)&&value>=band[0]&&value<=band[1]);
  return plausible.length>=MIN_REFRESH_SAMPLES?median(plausible):null;
}

// Missed callback opportunities: an interval spanning k refreshes (k>1)
// misses k-1 presented opportunities. Returns clusters of consecutive
// overloaded intervals: {startIndex, missedFrames, spanIntervals}.
export function missedFrameClusters(intervals,refresh){
  if(!finite(refresh)||refresh<=0)return [];
  const clusters=[];let current=null;
  (intervals??[]).forEach((interval,index)=>{
    const ratio=interval/refresh;
    const missed=ratio>MISSED_RATIO?Math.max(1,Math.round(ratio)-1):0;
    if(missed>0){current??={startIndex:index,missedFrames:0,spanIntervals:0};current.missedFrames+=missed;current.spanIntervals++;}
    else if(current){clusters.push(current);current=null;}
  });
  if(current)clusters.push(current);
  return clusters;
}

// Position residuals: how far the rendered playhead trails the transport.
// The per-frame change of (audioBeat - beat) removes the constant skew
// between the two clocks. A frozen playhead shows as monotonic residual
// growth; a seek or late position update shows as a single large step.
export function positionResiduals(samples){
  const residuals=[],deltas=[];let previous=null;
  for(const sample of samples??[]){
    const residual=sample&&finite(sample.beat)&&finite(sample.audioBeat)?sample.audioBeat-sample.beat:null;
    if(residual===null){deltas.push(null);previous=null;continue;}
    residuals.push(residual);
    deltas.push(previous===null?null:residual-previous);
    previous=residual;
  }
  return {residuals,deltas};
}

// Analyse a steady-playback sample window. Flags are deliberately conservative:
// they exist to detect injected or recurring faults, not to fail a run on a
// single straggler frame (which pause/resume boundaries legitimately produce).
export function analyzeFrameSamples(samples,{refreshBand=DEFAULT_REFRESH_BAND}={}){
  const list=Array.isArray(samples)?samples.filter(Boolean):[];
  const intervals=list.map(sample=>sample?.intervalMs).filter(finite);
  const refreshMs=estimateRefreshMs(intervals,{band:refreshBand});
  const pacing=refreshMs?intervals.map(value=>value/refreshMs):[];
  const clusters=missedFrameClusters(intervals,refreshMs);
  const {residuals,deltas}=positionResiduals(list);
  const advances=[];
  for(let index=1;index<list.length;index++){
    const current=list[index],previous=list[index-1];
    if(finite(current?.audioBeat)&&finite(previous?.audioBeat))advances.push(current.audioBeat-previous.audioBeat);
  }
  const forward=advances.filter(value=>value>0);
  const step=forward.length?median(forward):null;
  const stallThreshold=step!==null?STALL_RATIO*step:Infinity;
  const jumpThreshold=step!==null?JUMP_RATIO*step:Infinity;
  let consecutiveStall=0,stallFrames=0,jumps=0,maxAbsDelta=0;
  for(const delta of deltas){
    if(delta===null){consecutiveStall=0;continue;}
    const magnitude=Math.abs(delta);
    if(magnitude>maxAbsDelta)maxAbsDelta=magnitude;
    if(magnitude>jumpThreshold){jumps++;consecutiveStall=0;}
    else if(delta>stallThreshold){
      consecutiveStall++;
      if(consecutiveStall>=STALL_FRAMES)stallFrames++;
    }else consecutiveStall=0;
  }
  return {
    samples:list.length,
    refreshMs,
    pacing:{...summary(pacing),unit:'interval / measured refresh'},
    intervals:summary(intervals),
    missed:{frames:clusters.reduce((total,cluster)=>total+cluster.missedFrames,0),clusters},
    positionResidual:{
      deltas:summary(deltas.filter(delta=>delta!==null).map(delta=>Math.abs(delta))),
      maxAbsDelta,
      jumps,
      stallFrames,
    },
    flags:{missedFrameFault:clusters.length>0,positionFault:jumps>0||stallFrames>0},
  };
}
