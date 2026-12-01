import { mkdir, writeFile } from 'node:fs/promises';

const vlq = n => { const out=[n&127]; while((n>>=7)) out.unshift((n&127)|128); return out; };
const text = (type, s) => {const bytes=Buffer.from(s);return [0xff,type,...vlq(bytes.length),...bytes];};
function midi(name, hands, notes, ambiguous=false, spacing=240) {
  const track=[...vlq(0),...text(0x03,name),...vlq(0),0xff,0x51,0x03,0x0f,0x42,0x40,
    ...vlq(0),0xff,0x58,0x04,0x04,0x02,0x18,0x08];
  for(let i=0;i<notes.length;i++) {
    // The preceding note-off advances 120 ticks; complete the requested spacing.
    const delta=i===0?0:spacing-120;
    track.push(...vlq(delta),...text(0x05,hands[i] ?? '?'),...vlq(0),0x99,notes[i],i%8===0?120:92);
    if (ambiguous && i===0) track.push(...vlq(0),0x99,38,90);
    track.push(...vlq(120),0x89,notes[i],0);
  }
  track.push(...vlq(0),0xff,0x2f,0x00);
  const head=Buffer.from([0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,0x01,0xe0]);
  const th=Buffer.from([0x4d,0x54,0x72,0x6b,(track.length>>>24)&255,(track.length>>>16)&255,(track.length>>>8)&255,track.length&255]);
  return Buffer.concat([head,th,Buffer.from(track)]);
}
function quarterReference() {
  const track=[...vlq(0),...text(0x03,'Quarter Note Reference'),...vlq(0),0xff,0x51,0x03,0x0b,0x71,0xb0,...vlq(0),0xff,0x58,0x04,0x04,0x02,0x18,0x08];
  for(let i=0;i<8;i++){track.push(...vlq(i===0?0:370),...text(0x05,i%2===0?'R':'L'),...vlq(0),0x99,38,100,...vlq(110),0x89,38,0);}
  track.push(...vlq(0),0xff,0x2f,0x00);const head=Buffer.from([0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,0x01,0xe0]);const th=Buffer.from([0x4d,0x54,0x72,0x6b,(track.length>>>24)&255,(track.length>>>16)&255,(track.length>>>8)&255,track.length&255]);return Buffer.concat([head,th,Buffer.from(track)]);
}
function performanceMidi({name,bars,bpm=120,subdivision=4,simultaneousEvery=0}) {
  const microseconds=Math.round(60_000_000/bpm),spacing=Math.round(480/subdivision),gate=Math.max(1,Math.floor(spacing/2));
  const track=[...vlq(0),...text(0x03,name),...vlq(0),0xff,0x51,0x03,(microseconds>>>16)&255,(microseconds>>>8)&255,microseconds&255,
    ...vlq(0),0xff,0x58,0x04,0x04,0x02,0x18,0x08];
  const onsets=bars*4*subdivision;
  let noteCount=0;
  for(let i=0;i<onsets;i++){
    const notes=simultaneousEvery&&i%simultaneousEvery===0?[38,36]:[38];
    const advance=i===0?0:spacing-gate;
    track.push(...vlq(advance),...text(0x05,i%2===0?'R':'L'));
    notes.forEach((note,index)=>track.push(...vlq(0),0x99,note,i%16===0?120:92+index*4));
    notes.forEach((note,index)=>track.push(...vlq(index===0?gate:0),0x89,note,0));
    noteCount+=notes.length;
  }
  track.push(...vlq(0),0xff,0x2f,0x00);
  const head=Buffer.from([0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,0x01,0xe0]);
  const th=Buffer.from([0x4d,0x54,0x72,0x6b,(track.length>>>24)&255,(track.length>>>16)&255,(track.length>>>8)&255,track.length&255]);
  return {bytes:Buffer.concat([head,th,Buffer.from(track)]),noteCount};
}
await mkdir('web/public/exercises',{recursive:true});
await writeFile('web/public/exercises/single-paradiddle.mid',midi('Single Paradiddle','RLRRLRLL'.repeat(4).split(''),Array(32).fill(38)));
await writeFile('web/public/exercises/single-stroke-roll.mid',midi('Single Stroke Roll','RLRLRLRL'.repeat(4).split(''),Array(32).fill(38)));
await writeFile('web/public/exercises/ambiguous-sticking.mid',midi('Ambiguous Sticking',['R','L'],[38,38],true));
await writeFile('web/public/exercises/quarter-note-reference.mid',quarterReference());
await mkdir('web/public/exercises/rudiments',{recursive:true});
await writeFile('web/public/exercises/rudiments/12_beginner_single_strokes.mid',midi('Single Strokes — Beginner','RLRLRLRL'.split(''),Array(8).fill(38),false,480));
await writeFile('web/public/exercises/rudiments/13_beginner_paradiddle.mid',midi('Single Paradiddle — Beginner','RLRRLRLL'.repeat(2).split(''),Array(16).fill(38)));

const performanceFixtures={
  small:{name:'Performance Small',bars:4,bpm:60,subdivision:4},
  medium:{name:'Performance Medium',bars:30,bpm:120,subdivision:4},
  large:{name:'Performance Large',bars:125,bpm:180,subdivision:4},
  extreme:{name:'Performance Extreme',bars:625,bpm:240,subdivision:4},
  dense:{name:'Performance Dense',bars:64,bpm:240,subdivision:8,simultaneousEvery:4},
};
await mkdir('web/public/exercises/performance',{recursive:true});
const manifest={schemaVersion:1,generatedAt:'deterministic',fixtures:{}};
for(const [id,definition] of Object.entries(performanceFixtures)){
  const {bytes,noteCount}=performanceMidi(definition);
  await writeFile(`web/public/exercises/performance/${id}.mid`,bytes);
  manifest.fixtures[id]={...definition,noteCount};
}
await writeFile('web/public/exercises/performance/manifest.json',`${JSON.stringify(manifest,null,2)}\n`);

// ---------------------------------------------------------------------------
// Additional fundamentals catalogue (issue 113, section 2).
// Deterministic 60 BPM 4/4 arrangements built from the spec table. Sticking
// lyrics label every stroke individually: "R"/"L" on hand strokes, "F" on foot
// strokes so feet never receive a hand label. Simultaneous onsets carry one
// lyric per note in file order (positional pairing in the parser).
const FPPQ = 480;
const SNARE = 38, KICK = 36, HAT = 42, TOM1 = 50, TOM2 = 47, TOM3 = 43;
const V = { normal: 80, accent: 110, ghost: 45, kick: 90 };

function fundamentalMidi(name, onsets, { bpm = 60, gate = 120 } = {}) {
  const micros = Math.round(60_000_000 / bpm);
  const track = [...vlq(0), ...text(0x03, name), ...vlq(0), 0xff, 0x51, 0x03,
    (micros >>> 16) & 255, (micros >>> 8) & 255, micros & 255,
    ...vlq(0), 0xff, 0x58, 0x04, 0x04, 0x02, 0x18, 0x08];
  const events = [];
  for (const { t, notes } of onsets) {
    notes.forEach((note, index) => {
      if (note.h) events.push({ t, order: index * 2, bytes: [...text(0x05, note.h)] });
      events.push({ t, order: index * 2 + 1, bytes: [0x99, note.n, note.v] });
      events.push({ t: t + gate, order: -1, bytes: [0x89, note.n, 0] });
    });
  }
  events.sort((a, b) => a.t - b.t || a.order - b.order);
  let last = 0;
  for (const e of events) {
    track.push(...vlq(e.t - last), ...e.bytes);
    last = e.t;
  }
  track.push(...vlq(0), 0xff, 0x2f, 0x00);
  const head = Buffer.from([0x4d,0x54,0x68,0x64,0,0,0,6,0,0,0,1,0x01,0xe0]);
  const th = Buffer.from([0x4d,0x54,0x72,0x6b,(track.length>>>24)&255,(track.length>>>16)&255,(track.length>>>8)&255,track.length&255]);
  return Buffer.concat([head, th, Buffer.from(track)]);
}

const hand = (i, lead = 0) => ((i + lead) % 2 ? 'L' : 'R');
const alternatingSnare = (bars, spacing, velocity = () => V.normal, lead = 0) => {
  const onsets = [];
  const count = bars * 4 * (FPPQ / spacing);
  for (let i = 0; i < count; i++) {
    onsets.push({ t: i * spacing, notes: [{ n: SNARE, v: velocity(i), h: hand(i, lead) }] });
  }
  return onsets;
};
const doubles = (bars, spacing) => {
  const onsets = [];
  const perBeat = FPPQ / spacing;
  for (let b = 0; b < bars * 4; b++) {
    for (let k = 0; k < perBeat; k++) {
      onsets.push({ t: b * FPPQ + k * spacing, notes: [{ n: SNARE, v: V.normal, h: k < perBeat / 2 ? 'R' : 'L' }] });
    }
  }
  return onsets;
};
// Alternating snare with a kick on every beat. The kick coincides with the
// first stroke of each beat; continuous alternating sticking keeps the
// coincidence hand alternating for triplets (3 is odd) and fixed on R for
// quarters, eighths and sixteenths.
const singlesWithKick = (bars, spacing, { snareVelocity = V.normal } = {}) => {
  const onsets = [];
  const perBeat = FPPQ / spacing;
  let i = 0;
  for (let b = 0; b < bars * 4; b++) {
    for (let k = 0; k < perBeat; k++, i++) {
      const notes = [{ n: SNARE, v: snareVelocity, h: hand(i) }];
      if (k === 0) notes.push({ n: KICK, v: V.kick, h: 'F' });
      onsets.push({ t: b * FPPQ + k * spacing, notes });
    }
  }
  return onsets;
};
const groove = (bars, subdivision, offset = 0) => {
  const onsets = [];
  const spacing = FPPQ / subdivision;
  for (let b = 0; b < bars * 4; b++) {
    for (let k = 0; k < subdivision; k++) {
      const notes = [{ n: HAT, v: V.normal, h: 'R' }];
      if (k === 0) {
        if (b % 2 === 0) notes.push({ n: KICK, v: V.kick, h: 'F' });
        else notes.push({ n: SNARE, v: V.normal, h: 'L' });
      }
      onsets.push({ t: offset + b * FPPQ + k * spacing, notes });
    }
  }
  return onsets;
};
const fillBar = (offset) => {
  const kit = [SNARE, TOM1, TOM2, TOM3];
  const onsets = [];
  for (let i = 0; i < 8; i++) {
    onsets.push({ t: offset + i * 240, notes: [{ n: kit[Math.floor(i / 2)], v: V.normal, h: hand(i) }] });
  }
  return onsets;
};

const accentDisplacementEighths = () => alternatingSnare(4, 240, (i) => {
  const accent = Math.floor(i / 8) < 2 ? i % 2 === 0 : i % 2 === 1;
  return accent ? V.accent : V.normal;
});
const accentDisplacementSixteenths = () => alternatingSnare(4, 120, (i) => (
  i % 4 === Math.floor(i / 16) ? V.accent : V.normal
));
const accentAndGhostControl = () => {
  const onsets = [];
  for (let i = 0; i < 64; i++) {
    const leadR = Math.floor(i / 16) % 2 === 0;
    onsets.push({
      t: i * 120,
      notes: [{ n: SNARE, v: i % 4 === 0 ? V.accent : V.ghost, h: hand(i, leadR ? 0 : 1) }],
    });
  }
  return onsets;
};
const grooveAndFill = () => [
  ...groove(3, 2),
  ...fillBar(3 * FPPQ * 4),
  ...groove(3, 2, 4 * FPPQ * 4),
  ...fillBar(7 * FPPQ * 4),
];

const fundamentals = [
  { id: 'f01_singles_quarters', name: 'Singles — Quarters', onsets: alternatingSnare(4, 480) },
  { id: 'f02_singles_eighths', name: 'Singles — Eighths', onsets: alternatingSnare(4, 240) },
  { id: 'f03_singles_triplets', name: 'Singles — Triplets', onsets: alternatingSnare(4, 160) },
  { id: 'f04_singles_sixteenths', name: 'Singles — Sixteenths', onsets: alternatingSnare(4, 120) },
  { id: 'f05_doubles_eighths', name: 'Doubles — Eighths', onsets: doubles(4, 240) },
  { id: 'f06_doubles_sixteenths', name: 'Doubles — Sixteenths', onsets: doubles(4, 120) },
  { id: 'f07_singles_kick_quarters', name: 'Singles with Kick — Quarters', onsets: singlesWithKick(8, 480) },
  { id: 'f08_singles_kick_eighths', name: 'Singles with Kick — Eighths', onsets: singlesWithKick(8, 240, { snareVelocity: 90 }) },
  { id: 'f09_singles_kick_triplets', name: 'Singles with Kick — Triplets', onsets: singlesWithKick(8, 160) },
  { id: 'f10_singles_kick_sixteenths', name: 'Singles with Kick — Sixteenths', onsets: singlesWithKick(8, 120) },
  { id: 'f11_accent_displacement_eighths', name: 'Accent Displacement — Eighths', onsets: accentDisplacementEighths() },
  { id: 'f12_accent_displacement_sixteenths', name: 'Accent Displacement — Sixteenths', onsets: accentDisplacementSixteenths() },
  { id: 'f13_accent_ghost_control', name: 'Accent and Ghost Control', onsets: accentAndGhostControl() },
  { id: 'f14_basic_groove_quarters', name: 'Basic Groove — Quarters', onsets: groove(8, 1) },
  { id: 'f15_basic_groove_eighths', name: 'Basic Groove — Eighths', onsets: groove(8, 2) },
  { id: 'f16_basic_groove_moving_kick', name: 'Basic Groove — Moving Kick', onsets: (() => {
    const kicks = new Set([0, 960, 1200, 1680]);
    const onsets = [];
    for (let b = 0; b < 32; b++) {
      for (let k = 0; k < 2; k++) {
        const notes = [{ n: HAT, v: V.normal, h: 'R' }];
        if (k === 0 && b % 2 === 1) notes.push({ n: SNARE, v: V.normal, h: 'L' });
        if (kicks.has(k * 240)) notes.push({ n: KICK, v: V.kick, h: 'F' });
        onsets.push({ t: b * FPPQ + k * 240, notes });
      }
    }
    return onsets;
  })() },
  { id: 'f17_groove_and_fill', name: 'Groove and Fill', onsets: grooveAndFill() },
];

for (const f of fundamentals) {
  await writeFile(`web/public/exercises/rudiments/${f.id}.mid`, fundamentalMidi(f.name, f.onsets));
}
