// Type declarations for the pure frame-metrics analysis used by the browser
// consistency test (issue 382). The implementation is plain ESM JavaScript.

export interface PlayheadConsistencySample {
  intervalMs?: number | null;
  beat?: number | null;
  referenceBeat?: number | null;
  transportBeat?: number | null;
}

export interface PlayheadConsistencyOptions {
  loopBeats?: number | null;
  toleranceBeats?: number;
  jitterBeats?: number;
  refreshMs?: number | null;
  longFrameRatio?: number;
}

export interface SignedSummary {
  samples: number;
  p50: number | null;
  p95: number | null;
  p99: number | null;
  max: number | null;
  maxAbs: number | null;
  bias: number | null;
}

export interface PlayheadConsistencyAnalysis {
  samples: number;
  loopBeats: number | null;
  toleranceBeats: number;
  pacing: { refreshMs: number | null; [key: string]: number | null | string };
  wraps: number;
  monotonic: { backwardSteps: number; maxBackwardBeats: number; rewindFault: boolean };
  production: SignedSummary & { fault: boolean };
  reference: SignedSummary & { fault: boolean };
  recovery: { longFrames: number; unrecovered: number; fault: boolean };
  flags: { projectionFault: boolean; referenceFault: boolean; recoveryFault: boolean };
}

export function analyzePlayheadConsistency(
  samples: PlayheadConsistencySample[] | null | undefined,
  options?: PlayheadConsistencyOptions,
): PlayheadConsistencyAnalysis;
