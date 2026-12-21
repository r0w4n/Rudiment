// Split from rudiment.spec.ts by feature area (issue 461).
import { test, expect } from './fixtures';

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
