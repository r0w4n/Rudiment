// Shared authored fixture for the engraving and highway/playback browser
// checks. One event list is the source of truth: the notation test renders it
// directly as exercise hits, and the highway test encodes the same events as
// MIDI and imports them through the production parser. The two surfaces must
// therefore agree on bars, onsets, sticking, the simultaneous chord, the accent
// and the rests without either test restating the material.

export const METER = { numerator: 4, denominator: 4 } as const;
export const BAR_COUNT = 4;

export type AuthoredEvent = {
  beat: number;
  note: number;
  instrument: 'kick' | 'snare' | 'closed_hat';
  hand: 'R' | 'L' | 'F';
  accent?: boolean;
};

// Bar 1: alternating hands. Bar 2: one simultaneous kick/snare/hat chord.
// Bars 2-3: silence. Bar 4: a single accented left stroke followed by a rest.
export const AUTHORED_EVENTS: readonly AuthoredEvent[] = [
  { beat: 0, note: 38, instrument: 'snare', hand: 'R' },
  { beat: 1, note: 38, instrument: 'snare', hand: 'L' },
  { beat: 4, note: 36, instrument: 'kick', hand: 'F' },
  { beat: 4, note: 38, instrument: 'snare', hand: 'R' },
  { beat: 4, note: 42, instrument: 'closed_hat', hand: 'R' },
  { beat: 15, note: 38, instrument: 'snare', hand: 'L', accent: true },
];

export const AUTHORED_ONSETS = [...new Set(AUTHORED_EVENTS.map(event => event.beat))].sort((a, b) => a - b);

// The direct-render form consumed by `rudiment.renderScore`.
export function authoredHits() {
  return AUTHORED_EVENTS.map(event => ({
    beat: event.beat,
    notation_beat: event.beat,
    notation_duration_beats: 1,
    instrument: event.instrument,
    note: event.note,
    hand: event.hand,
    accent: Boolean(event.accent),
  }));
}

const variableLength = (value: number): number[] => {
  if (value < 128) return [value];
  const bytes = [value & 0x7f];
  let rest = value >> 7;
  while (rest > 0) {
    bytes.unshift((rest & 0x7f) | 0x80);
    rest >>= 7;
  }
  return bytes;
};

// Minimal single-track SMF carrying the same events as `AUTHORED_EVENTS`.
// Sticking travels as aligned lyric meta events (the parser's production
// vocabulary), and the accent is an ordinary high velocity.
export function authoredMidi(ppq = 480): Buffer {
  const header = Buffer.alloc(14);
  header.write('MThd', 0);
  header.writeUInt32BE(6, 4);
  header.writeUInt16BE(0, 8);
  header.writeUInt16BE(1, 10);
  header.writeUInt16BE(ppq, 12);

  type Event = { tick: number; order: number; bytes: number[] };
  const events: Event[] = [
    { tick: 0, order: 0, bytes: [0xff, 0x51, 0x03, 0x07, 0xa1, 0x20] }, // 120 BPM
    { tick: 0, order: 0, bytes: [0xff, 0x58, 0x04, METER.numerator, 2, 0x18, 0x08] },
  ];
  AUTHORED_EVENTS.forEach((event, index) => {
    const tick = Math.round(event.beat * ppq);
    const velocity = event.accent ? 120 : 100;
    // Lyrics precede the note-ons at a tick; simultaneous labels are emitted
    // in the same order as their notes so positional pairing is unambiguous.
    events.push({ tick, order: index * 2, bytes: [0xff, 0x05, 1, event.hand.charCodeAt(0)] });
    events.push({ tick, order: index * 2 + 1, bytes: [0x99, event.note, velocity] });
    events.push({ tick: tick + 120, order: index * 2 + 1, bytes: [0x89, event.note, 0] });
  });
  events.sort((left, right) => left.tick - right.tick || left.order - right.order);

  const track: number[] = [];
  let previousTick = 0;
  for (const event of events) {
    track.push(...variableLength(event.tick - previousTick), ...event.bytes);
    previousTick = event.tick;
  }
  track.push(...variableLength(1), 0xff, 0x2f, 0x00);

  const trackData = Buffer.from(track);
  const trackHeader = Buffer.alloc(8);
  trackHeader.write('MTrk', 0);
  trackHeader.writeUInt32BE(trackData.length, 4);
  return Buffer.concat([header, trackHeader, trackData]);
}
