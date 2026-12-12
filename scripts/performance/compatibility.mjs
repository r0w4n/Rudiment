// Environment compatibility for relative performance regression checks.
// Structured browser metadata is `{ channel, version }`; older reports stored
// an executable path or user-agent string, so parse a Chrome major from those
// when one is actually present and report it as unknown otherwise.

export function browserMajor(value) {
  if (value && typeof value === 'object') {
    const raw = value.major ?? value.version;
    if (raw === undefined || raw === null) return null;
    const match = String(raw).match(/^(\d+)/);
    return match?.[1] ?? null;
  }
  if (typeof value !== 'string') return null;
  // A path such as `.../chromium-1194/chrome-mac/Chromium.app/...` identifies a
  // Playwright browser revision, not a Chrome major, so it must stay unknown.
  const match = value.match(/(?:HeadlessChrome|Chrome|Chromium)\/(\d+)(?:\.|$)/);
  return match?.[1] ?? null;
}

export function describeBrowser(value) {
  if (value && typeof value === 'object') {
    const channel = value.channel ?? 'browser';
    return `${channel} ${value.version ?? value.major ?? 'unknown'}`;
  }
  return typeof value === 'string' ? value : 'unknown';
}

export function compareEnvironment(baseline, current, { matchingWorkloads = true } = {}) {
  const reasons = [];
  const baselineMajor = browserMajor(baseline?.browser);
  const currentMajor = browserMajor(current?.browser);
  if (baseline?.platform !== current?.platform) {
    reasons.push(`platform differs (${baseline?.platform ?? 'unknown'} versus ${current?.platform ?? 'unknown'})`);
  }
  if (baseline?.arch !== current?.arch) {
    reasons.push(`architecture differs (${baseline?.arch ?? 'unknown'} versus ${current?.arch ?? 'unknown'})`);
  }
  // Relative latency comparisons are only meaningful on the same hardware.
  // GitHub runners share a platform/architecture but their CPU models differ,
  // and a baseline recorded on a faster CPU reports every metric as regressed.
  if (!baseline?.cpuModel) {
    reasons.push('baseline CPU model is unknown');
  } else if (!current?.cpuModel) {
    reasons.push('current CPU model is unknown');
  } else if (baseline.cpuModel !== current.cpuModel) {
    reasons.push(`CPU model differs (${baseline.cpuModel} versus ${current.cpuModel})`);
  }
  if (baselineMajor === null) {
    reasons.push(`baseline browser major is unknown (${describeBrowser(baseline?.browser)})`);
  } else if (currentMajor === null) {
    reasons.push(`current browser major is unknown (${describeBrowser(current?.browser)})`);
  } else if (baselineMajor !== currentMajor) {
    reasons.push(`browser major differs (${baselineMajor} versus ${currentMajor})`);
  }
  if (!matchingWorkloads) reasons.push('scenario workloads differ');
  return { comparable: reasons.length === 0, reasons, baselineMajor, currentMajor };
}
