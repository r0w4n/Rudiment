// A one-shot readiness signal for calls that can race application binding.
export function createCallbackReady() {
  let resolveReady;
  const ready = new Promise((resolve) => {
    resolveReady = resolve;
  });
  return {
    ready,
    signalReady() {
      resolveReady?.();
      resolveReady = null;
    },
  };
}
