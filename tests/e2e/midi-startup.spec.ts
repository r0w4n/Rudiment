import { expect, test } from '@playwright/test';

// The bridge's public surface is the contract every bridge extraction must
// preserve: names stay identical and each entry keeps its kind. Sorted so the
// fixture does not depend on declaration order inside window.rudiment.
const BRIDGE_SURFACE: Record<string, string> = {
  addProfile: 'function',
  audioDiagnostics: 'function',
  audioOutputRunning: 'function',
  audioState: 'function',
  autoConnectMidi: 'function',
  bindDrop: 'function',
  bindPresentationSnapshot: 'function',
  bindScoreSelection: 'function',
  bridgeBuild: 'function',
  cancelExerciseLoad: 'function',
  chooseMidi: 'function',
  clearCoachHistory: 'function',
  clearHistory: 'function',
  clearScoreFeedback: 'function',
  clearScoreFeedbackPreserveViewport: 'function',
  configuredMidiInputId: 'function',
  connectMidi: 'function',
  currentAudioBeat: 'function',
  deleteImport: 'function',
  deleteProfile: 'function',
  diagnosticsSnapshot: 'function',
  enableMultiUser: 'function',
  ensureAudio: 'function',
  exportHistory: 'function',
  exportPlayheadDebugCsv: 'function',
  fetchBundledMidi: 'function',
  flushScoreFeedback: 'function',
  getCoachHistoryContext: 'function',
  identifyMetronomeBuffer: 'function',
  importHistory: 'function',
  loadBundled: 'function',
  loadBundledFromLibrary: 'function',
  loadFavourites: 'function',
  loadImport: 'function',
  loadImports: 'function',
  loadLatestCoachLesson: 'function',
  loadPracticeTime: 'function',
  loadProfileRegistry: 'function',
  loadProfiles: 'function',
  loadSavedImport: 'function',
  loadSessionDetail: 'function',
  loadSessionPage: 'function',
  loadSessions: 'function',
  loadSettings: 'function',
  loadWarmUpSessions: 'function',
  mountPresentationRenderer: 'function',
  pauseAudio: 'function',
  performanceDiagnostics: 'function',
  playDrum: 'function',
  playSnare: 'function',
  playheadDebugCsv: 'function',
  playheadDebugSnapshot: 'function',
  playheadHudSnapshot: 'function',
  presentationActive: 'function',
  presentationConfiguration: 'function',
  presentationExerciseChanged: 'function',
  presentationJudgements: 'function',
  previewClick: 'function',
  queueScoreFeedback: 'function',
  renameProfile: 'function',
  renderScore: 'function',
  resetDiagnostics: 'function',
  resetLocalSetup: 'function',
  resetPerformanceDiagnostics: 'function',
  resetPlayheadDebug: 'function',
  saveCoachLesson: 'function',
  saveFavourites: 'function',
  saveHighwayMode: 'function',
  saveImport: 'function',
  saveLastImport: 'function',
  saveLibraryFilters: 'function',
  saveNotationTheme: 'function',
  saveOnboardingSkip: 'function',
  saveProfile: 'function',
  saveSession: 'function',
  saveSettings: 'function',
  saveWarmUpSession: 'function',
  savedHighwayMode: 'function',
  savedLibraryFilters: 'function',
  savedNotationTheme: 'function',
  savedOnboardingSkip: 'function',
  scrollScoreToBeat: 'function',
  selectMidi: 'function',
  selectedMidiInputId: 'function',
  selectProfile: 'function',
  sessionLoadStats: 'function',
  setAdaptiveFocusBar: 'function',
  setAudioTempo: 'function',
  setBeatPattern: 'function',
  setClickMix: 'function',
  setDiagnostic: 'function',
  setHighwayMode: 'function',
  setPracticeActive: 'function',
  setRepeatedTarget: 'function',
  setSelectedBars: 'function',
  setVolumes: 'function',
  setWakeLockActive: 'function',
  settledAudioBeat: 'function',
  startAudio: 'function',
  startCalibration: 'function',
  stopAudio: 'function',
  stopCalibration: 'function',
  switchUser: 'function',
  trapDialogTab: 'function',
  unbindPresentation: 'function',
  updateScore: 'function',
};

// Issue #34: first-run setup moved to a dedicated onboarding page shown from
// the first paint, and the delayed three-second startup MIDI modal is retired.

test('fresh profile shows onboarding immediately without waiting for MIDI', async ({ page }) => {
  await page.clock.install();
  await page.addInitScript(() => {
    (window as any).__midiRequests = 0;
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: () => {
        (window as any).__midiRequests += 1;
        return new Promise(() => {});
      },
    });
  });

  await page.goto('/');
  // Onboarding is the first page: the heading is there before MIDI discovery
  // resolves and the workspace stays inert behind it.
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#onboarding-title')).toHaveText("Let's get you set up.");
  await expect(page.locator('.onboarding-actions button')).toHaveCount(2);
  await expect(page.locator('#onboarding-warm-up')).toHaveText('Start personalised warm-up');
  await expect(page.locator('#onboarding-enter')).toHaveText('Enter practice workspace');
  await expect(page.locator('main.app')).toHaveAttribute('inert', '');
  await expect(page.locator('.onboarding .midi-state')).toContainText('Checking for MIDI drums');
  // Latency calibration is owned by startup setup (issue 345).
  const calibration = page.locator('.onboarding-calibration');
  await expect(calibration).toBeVisible();
  await expect(calibration.getByRole('heading', { name: 'Latency calibration' })).toBeVisible();
  await expect(calibration.getByRole('button', { name: 'Start guided calibration' })).toBeVisible();
  await expect(calibration.getByLabel('Manual offset')).toBeVisible();
  await expect.poll(() => page.evaluate(() => (window as any).__midiRequests)).toBe(1);
  // The startup modal timer is retired: no MIDI connection dialog surfaces.
  await page.clock.fastForward(10_000);
  await expect(page.getByRole('dialog', { name: /MIDI connection/i })).toHaveCount(0);
  // Practice remains reachable without MIDI.
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('main.app')).not.toHaveAttribute('inert', '');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  await expect(page.locator('#onboarding')).toBeHidden();
});

test('a connected kit appears on onboarding without dismissing it or opening a modal', async ({ page }) => {
  await page.clock.install();
  await page.addInitScript(() => {
    const input = {
      id: 'auto-kit',
      name: 'Auto Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
  });

  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('.onboarding .midi-state')).toContainText('Auto Kit · connected');
  await page.clock.fastForward(10_000);
  await expect(page.getByRole('dialog', { name: /MIDI connection/i })).toHaveCount(0);
  await expect(page.locator('#onboarding')).toBeVisible();
});

test('display choice applies to the workspace and opting out persists', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  await page
    .locator('#onboarding')
    .getByRole('button', { name: /Highway/ })
    .click();
  await expect(page.locator('#onboarding').getByRole('button', { name: /Highway/ })).toHaveAttribute(
    'aria-pressed',
    'true',
  );
  await page.locator('.onboarding-skip input').check();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#highway svg')).toBeVisible();
  await expect(page.locator('#notation')).toBeHidden();
  expect(await page.evaluate(() => localStorage.getItem('rudiment-onboarding-skipped'))).toBe('true');
  expect(await page.evaluate(() => localStorage.getItem('rudiment-visualisation'))).toBe('highway');

  // Opted-out returning users never see onboarding again.
  await page.reload();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('#highway svg')).toBeVisible();
});

test('without opting out, dismissal is session-only and preferences persist', async ({ page }) => {
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  await page
    .locator('#onboarding')
    .getByRole('button', { name: /Notation/ })
    .click();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#notation svg')).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem('rudiment-onboarding-skipped'))).toBeNull();

  // The display choice persists, but onboarding is offered again next session.
  await page.reload();
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#notation svg')).toBeVisible();
});

test('settings reopens the setup page for MIDI configuration and returns to practice', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('rudiment-onboarding-skipped', 'true');
    Object.defineProperty(navigator, 'requestMIDIAccess', {
      configurable: true,
      value: () => new Promise(() => {}),
    });
  });
  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeHidden();
  await page.getByRole('button', { name: 'Open settings' }).click();
  await expect(page.getByRole('dialog', { name: 'Sound & drums' })).toBeVisible();
  await expect(page.getByLabel('Dark notation')).toBeVisible();

  // The Settings entry navigates to the existing setup page rather than a
  // separate MIDI selection popup.
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(page.getByRole('dialog', { name: 'Sound & drums' })).toBeHidden();
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('#onboarding-title')).toBeFocused();
  await expect(page.locator('.onboarding .midi-state')).toBeVisible();
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  // The round trip returns focus to the control that opened setup.
  await expect(page.getByRole('button', { name: 'Open settings' })).toBeFocused();
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
});

test('setup opened from settings stays open through a MIDI state event', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('rudiment-midi-input', 'returning-kit');
    const input = {
      id: 'returning-kit',
      name: 'Returning Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
  });

  await page.goto('/');
  // The configured kit is available, so the startup gate closes as usual.
  await expect(page.locator('#onboarding')).toBeHidden();

  // Reopening setup from Settings is a deliberate configuration visit. A MIDI
  // state event (Retry connection reports the configured input) must not
  // dismiss it the way the startup auto-dismiss does.
  await page.getByRole('button', { name: 'Open settings' }).click();
  await page.getByRole('button', { name: 'Open MIDI connection setup' }).click();
  await expect(page.locator('#onboarding')).toBeVisible();
  await page.locator('#onboarding').getByRole('button', { name: 'Retry connection' }).click();
  await expect(page.locator('#onboarding')).toBeVisible();

  // Only the explicit action returns to practice.
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
});

test('a previously configured available kit skips onboarding automatically', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('rudiment-midi-input', 'returning-kit');
    const input = {
      id: 'returning-kit',
      name: 'Returning Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
  });

  await page.goto('/');
  // Onboarding is the first paint, then closes as soon as the configured kit
  // reports connected and selected.
  await expect(page.locator('#onboarding')).toBeHidden();
  await expect(page.locator('main.app')).not.toHaveAttribute('inert', '');
  await expect(page.getByRole('button', { name: /Start practice/ })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem('rudiment-midi-input'))).toBe('returning-kit');
});

test('issue 909: drum input cannot start an exercise behind the setup page', async ({ page }) => {
  await page.addInitScript(() => {
    const input = {
      id: 'setup-kit',
      name: 'Setup Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null as null | ((event: unknown) => void),
      onstatechange: null,
      open: async () => input,
      close: async () => input,
      dispatch: (data: number[]) => input.onmidimessage?.({ data: new Uint8Array(data), timeStamp: performance.now() }),
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
    Object.assign(window, { __setupKitInput: input });
  });

  const dispatch = (data: number[]) => page.evaluate((bytes) => (window as any).__setupKitInput.dispatch(bytes), data);

  await page.goto('/');
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('.onboarding .midi-state')).toContainText('Setup Kit · connected');
  await expect.poll(() => page.evaluate(() => typeof (window as any).__setupKitInput.onmidimessage)).toBe('function');

  // A kick/snare hit while the setup page is open must not start the exercise
  // or begin any audio run behind the modal.
  await dispatch([0x99, 38, 108]);
  await page.waitForTimeout(250);
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  await expect(page.locator('.start-button')).toHaveAttribute('aria-label', /Start practice/);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(false);
  await page.keyboard.press('j');
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).rudiment.audioDiagnostics().activeRun)).toBe(false);

  // The kit's learning experience still works: Quick MIDI Learn captures a
  // pad while the setup page is open.
  await page.locator('#onboarding').getByRole('button', { name: 'Learn Kick' }).click();
  await dispatch([0x99, 60, 108]);
  await expect(page.locator('#onboarding')).toContainText('kick · note 60, channel 10');
  await expect(page.getByRole('button', { name: /Pause/ })).toHaveCount(0);

  // After the setup page is dismissed, drum-to-start works normally again.
  await page.getByRole('button', { name: 'Enter practice workspace' }).click();
  await expect(page.locator('#onboarding')).toBeHidden();
  await dispatch([0x99, 38, 108]);
  await expect(page.getByRole('button', { name: /Pause/ })).toBeVisible();
});

test('the bridge public surface keeps its names and kinds across slices', async ({ page }) => {
  await page.goto('/');
  await expect.poll(() => page.evaluate(() => Boolean((window as any).rudiment))).toBe(true);
  const surface = await page.evaluate(() =>
    Object.fromEntries(
      Object.keys((window as any).rudiment)
        .sort()
        .map((key) => [key, typeof (window as any).rudiment[key]]),
    ),
  );
  expect(surface).toEqual(BRIDGE_SURFACE);
});

test('a missing previously configured kit keeps onboarding available', async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem('rudiment-midi-input', 'missing-kit');
    const input = {
      id: 'other-kit',
      name: 'Other Kit',
      manufacturer: 'Test',
      type: 'input',
      state: 'connected',
      connection: 'open',
      onmidimessage: null,
      onstatechange: null,
      open: async () => input,
      close: async () => input,
    };
    const access = {
      inputs: new Map([[input.id, input]]),
      outputs: new Map(),
      sysexEnabled: false,
      onstatechange: null,
    };
    Object.defineProperty(navigator, 'requestMIDIAccess', { configurable: true, value: async () => access });
    Object.defineProperty(navigator, 'permissions', {
      configurable: true,
      value: { query: async () => ({ state: 'granted', onchange: null }) },
    });
  });

  await page.goto('/');
  await expect(page.locator('.onboarding .midi-state')).toContainText('Other Kit · connected');
  await expect(page.locator('#onboarding')).toBeVisible();
  await expect(page.locator('main.app')).toHaveAttribute('inert', '');
});
