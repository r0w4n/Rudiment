import { instrumentStaffKeys, instrumentMarkerLabel, pitchForHit } from './notation-pitches.mjs';
import {
  Renderer,
  Stave,
  StaveNote,
  StaveTie,
  GraceNote,
  GraceNoteGroup,
  Voice,
  Formatter,
  Beam,
  Annotation,
  AnnotationVerticalJustify,
  Articulation,
  BarlineType,
  Dot,
  Fraction,
  Tuplet,
  Metrics,
  VexFlow,
} from 'vexflow';

const STICKING_PLACEMENT = AnnotationVerticalJustify.BOTTOM;
const SYSTEM_MARK_BASELINE_CLEARANCE = 24;

// One renderer owns the notation surface, its playhead projection and its
// feedback painting. The bridge supplies the shared application state and
// platform integration it consumes; nothing here imports back into the
// bridge or schedules audio.
export function createNotation({
  diagnosticsDefault,
  diagnostics,
  performanceProfile,
  audio,
  audibleBeat,
  tempoAtBeat,
  visualMetronome,
  playheadHud,
  setHighwayMode,
  savedHighwayMode,
  downloadText,
}) {
  const SCORE_TOP_MARGIN = 30,
    SCORE_ROW_HEIGHT = 132,
    SCORE_BOTTOM_MARGIN = 10;
  let scoreData = {
    notes: [],
    svg: null,
    playhead: null,
    playheadOverlay: null,
    markerLayer: null,
    paintedGroups: new Set(),
    totalBeats: 16,
    meter: 4,
    container: null,
    bars: [],
    viewportWidth: 0,
    viewportHeight: 0,
    rowHeight: SCORE_ROW_HEIGHT,
    maxScroll: 0,
    cameraY: 0,
    preserveCameraBar: null,
    preserveViewportOnRewind: false,
    lastPlayheadRow: -1,
    lastPlayheadVisible: false,
    lastBeat: -Infinity,
    lastJudgements: [],
  };
  let pendingScoreFeedback = null,
    pendingScoreFeedbackFrame = 0,
    pendingScoreFeedbackTask = 0;
  let selectedBars = new Set();
  let scoreSelectionCallback = null;
  // Adaptive remediation focus (issue 195): while adaptive training guides
  // single-bar practice, the notation keeps the full sheet visible but subdues
  // every bar except the active remediation bar. `null` restores normal
  // contrast for full-sheet assessment, exit and stop.
  let adaptiveFocusBar = null;
  function applyAdaptiveFocusBar() {
    const svg = scoreData.svg;
    if (!svg) return;
    if (adaptiveFocusBar === null) svg.removeAttribute('data-adaptive-focus-bar');
    else svg.setAttribute('data-adaptive-focus-bar', String(adaptiveFocusBar));
    for (const note of svg.querySelectorAll('.score-note')) {
      note.classList.toggle(
        'adaptive-focus-muted',
        adaptiveFocusBar !== null && Number(note.dataset.scoreBar) !== adaptiveFocusBar,
      );
    }
    for (const label of svg.querySelectorAll('.score-measure-number')) {
      label.classList.toggle(
        'adaptive-focus-muted',
        adaptiveFocusBar !== null && Number(label.dataset.scoreBar) !== adaptiveFocusBar,
      );
    }
    for (const area of svg.querySelectorAll('.score-bar-highlight')) {
      const active = adaptiveFocusBar === Number(area.dataset.scoreBar);
      area.classList.toggle('adaptive-focus-active', active);
      // `aria-current` pairs the visual emphasis with a non-colour cue.
      if (active) area.setAttribute('aria-current', 'true');
      else area.removeAttribute('aria-current');
    }
  }
  function setAdaptiveFocusBar(bar) {
    const value = bar == null ? null : Number(bar);
    const focus = value !== null && Number.isInteger(value) ? value : null;
    if (focus === adaptiveFocusBar) return;
    adaptiveFocusBar = focus;
    applyAdaptiveFocusBar();
  }
  function applySelectedBarRange() {
    if (!scoreData.svg) return;
    for (const label of scoreData.svg.querySelectorAll('.score-measure-number[data-score-bar]')) {
      const bar = Number(label.dataset.scoreBar);
      label.classList.toggle('selected-bar-number', selectedBars.has(bar));
    }
    for (const area of scoreData.svg.querySelectorAll('.score-bar-highlight')) {
      const bar = Number(area.dataset.scoreBar),
        selected = selectedBars.has(bar);
      area.classList.toggle('selected', selected);
      area.setAttribute('aria-pressed', String(selected));
    }
  }
  function setSelectedBars(bars) {
    selectedBars = new Set(Array.isArray(bars) ? bars.map(Number) : []);
    applySelectedBarRange();
  }
  function bindScoreSelection(callback) {
    scoreSelectionCallback = callback;
  }
  // C05b4 (#680): the one Rust-selected repeated timing target, marked on the
  // authored expected note only. `null` clears it. The marker is presentation
  // state derived from the decision; it never parses MIDI, decides scoring or
  // schedules audio, and no per-hit work happens here — one boundary sets or
  // clears a single dashed ring around the authored notehead. The accessible
  // instruction lives on the ring itself, so per-hit judgement feedback keeps
  // managing the notehead's own role and label without conflict.
  let repeatedTarget = null;
  function repeatedTargetKey(target) {
    if (!target) return null;
    return `${target.bar}|${target.offset_micro_beats}|${target.instrument}|${target.authored_order}`;
  }
  function clearRepeatedTargetMarker() {
    const svg = scoreData.svg;
    if (!svg) return;
    for (const group of svg.querySelectorAll('.score-note[data-repeated-target="true"]')) {
      delete group.dataset.repeatedTarget;
      delete group.dataset.targetOffsetMicroBeats;
      delete group.dataset.targetInstrument;
      delete group.dataset.targetAuthoredOrder;
      delete group.dataset.targetHeadIndex;
      for (const ring of group.querySelectorAll('.repeated-target-ring')) ring.remove();
    }
  }
  function applyRepeatedTargetMarker(target) {
    const svg = scoreData.svg;
    if (!svg) return;
    clearRepeatedTargetMarker();
    if (!target) return;
    // The source index identifies the exact authored event even when playback
    // omits earlier bars or engraving quantizes its onset into another bar.
    const authoredOrder = Number(target.authored_order);
    const chosen = scoreData.notes.find((meta) => meta.authoredOrder === authoredOrder && !meta.hit.grace);
    if (!chosen || instrumentForHit(chosen.hit) !== target.instrument) return;
    const { group, notehead, headBounds: bounds, headText } = chosen;
    if (!group || !notehead) return;
    const ring = document.createElementNS('http://www.w3.org/2000/svg', 'ellipse');
    if (bounds) {
      ring.setAttribute('cx', String(bounds.cx));
      ring.setAttribute('cy', String(bounds.cy));
      ring.setAttribute('rx', String(bounds.r * 1.45));
      ring.setAttribute('ry', String(bounds.r * 1.2));
    } else {
      if (!headText) return;
      const box = headText.getBBox(),
        r = Math.max(6, box.width * 0.84);
      ring.setAttribute('cx', String(box.x + box.width / 2));
      ring.setAttribute('cy', String(box.y + box.height / 2));
      ring.setAttribute('rx', String(r * 1.45));
      ring.setAttribute('ry', String(r * 1.2));
    }
    ring.setAttribute('class', 'repeated-target-ring');
    ring.setAttribute('fill', 'none');
    ring.setAttribute('stroke', 'currentColor');
    ring.setAttribute('stroke-width', '2.2');
    ring.setAttribute('stroke-dasharray', '4 3');
    ring.setAttribute('role', 'img');
    ring.setAttribute('aria-label', String(target.instruction ?? 'Repeated timing target'));
    group.dataset.repeatedTarget = 'true';
    group.dataset.targetOffsetMicroBeats = String(target.offset_micro_beats);
    group.dataset.targetInstrument = target.instrument;
    group.dataset.targetAuthoredOrder = String(authoredOrder);
    group.dataset.targetHeadIndex = String(chosen.headIndex);
    notehead.appendChild(ring);
  }
  function setRepeatedTarget(target) {
    const next = target ?? null;
    if (repeatedTargetKey(repeatedTarget) === repeatedTargetKey(next)) {
      const nextInstruction = String(next?.instruction ?? 'Repeated timing target');
      const currentInstruction = String(repeatedTarget?.instruction ?? 'Repeated timing target');
      if (next && nextInstruction !== currentInstruction) {
        repeatedTarget = next;
        const ring = scoreData.svg?.querySelector('.repeated-target-ring');
        if (ring) ring.setAttribute('aria-label', nextInstruction);
        else applyRepeatedTargetMarker(next);
      }
      return;
    }
    repeatedTarget = next;
    applyRepeatedTargetMarker(next);
  }
  let scoreResizeObserver = null;
  let scoreScrollContainer = null;
  const handText = (hand) => (hand === 'R' ? 'R' : hand === 'L' ? 'L' : '·');
  const durationTable = [
    [4, 'w', false, false],
    [3, 'h', true, false],
    [2, 'h', false, false],
    [1.5, 'q', true, false],
    [1, 'q', false, false],
    [0.75, '8', true, false],
    [2 / 3, 'q', false, true],
    [0.5, '8', false, false],
    [0.375, '16', true, false],
    [1 / 3, '8', false, true],
    [0.25, '16', false, false],
    [1 / 6, '16', false, true],
    [0.125, '32', false, false],
  ];
  const durationSpec = (beats) =>
    durationTable.find(([value]) => Math.abs(value - beats) < 0.001) ?? durationTable.at(-1);
  const writtenDuration = (beats) => {
    const [, duration, , tuplet] = durationSpec(beats);
    return tuplet ? `${duration}t` : duration;
  };
  function noteWithDuration(keys, beats, rest = false) {
    const [, duration, dotted, tuplet] = durationSpec(beats),
      note = new StaveNote({ keys, duration: `${duration}${rest ? 'r' : ''}`, clef: 'percussion', stemDirection: 1 });
    if (dotted) {
      Dot.buildAndAttach([note], { all: !rest });
      note.applyTickMultiplier(3, 2);
    }
    if (tuplet) note.rudimentTuplet = true;
    return note;
  }
  function restValues(gap) {
    const values = [];
    let left = gap;
    for (const [value] of durationTable)
      while (left >= value - 0.001) {
        values.push(value);
        left -= value;
      }
    if (left > 0.001) values.push(0.25);
    return values;
  }
  function tupletsFor(slots) {
    const groups = [];
    let run = [];
    const flush = () => {
      for (let index = 0; index + 2 < run.length; index += 3) groups.push(run.slice(index, index + 3));
      run = [];
    };
    for (const slot of slots) {
      if (slot.rudimentTuplet) run.push(slot);
      else flush();
    }
    flush();
    return groups.map((notes) => new Tuplet(notes, { numNotes: 3, notesOccupied: 2, bracketed: true }));
  }
  function instrumentForHit(hit) {
    // Rust classifies MIDI notes; engraving must not silently reinterpret them.
    if (!hit.instrument) throw new Error('Notation requires a classified instrument');
    return hit.instrument;
  }
  function articulationForHit(hit) {
    return hit.articulation ?? 'unspecified';
  }
  function renderScore(
    exercise,
    minimumRowHeightOverride = 0,
    layoutPass = 0,
    focusBarOverride = null,
    topMarginOverride = 0,
  ) {
    const profileStart = performanceProfile.enabled && layoutPass === 0 ? performance.now() : 0;
    const element = document.getElementById('notation');
    if (!element) return;
    const isResize = scoreData.exercise === exercise;
    const previousExercise = scoreData.exercise;
    if (
      previousExercise &&
      (previousExercise.id !== exercise.id ||
        previousExercise.content_hash !== exercise.content_hash ||
        previousExercise.selected_track !== exercise.selected_track)
    )
      repeatedTarget = null;
    const active = document.activeElement;
    const focusBar =
      focusBarOverride ??
      (isResize && element.contains(active) && active?.classList.contains('score-bar-highlight')
        ? Number(active.dataset.scoreBar)
        : null);
    element.innerHTML = '';
    const previousBeat = isResize && Number.isFinite(scoreData.lastBeat) ? scoreData.lastBeat : -99;
    const previousJudgements = isResize ? scoreData.lastJudgements : [];
    if (!isResize) {
      element.scrollTop = 0;
      element.scrollLeft = 0;
    }
    const hits = exercise.hits,
      metersPerBar = (exercise.meter_numerator * 4) / Math.max(1, exercise.meter_denominator);
    const lastBeat = hits.reduce((last, hit) => Math.max(last, hit.notation_beat ?? hit.beat), 0);
    const barCount = Math.max(1, Math.floor(lastBeat / metersPerBar) + 1);
    const onsetGroupsByBar = Array.from({ length: barCount }, () => new Map()),
      onsetBuckets = new Map(),
      graceHits = [];
    const authoredOrderByHit = new Map(hits.map((hit, index) => [hit, index]));
    for (const hit of hits) {
      const position = hit.notation_beat ?? hit.beat;
      if (!Number.isFinite(position)) continue;
      if (hit.grace) {
        graceHits.push({ hit, position });
        continue;
      }
      const bar = Math.floor((position + 0.001) / metersPerBar);
      if (bar < 0 || bar >= barCount) continue;
      const key = position.toFixed(4),
        groups = onsetGroupsByBar[bar];
      let group = groups.get(key);
      if (!group) {
        group = { position, hits: [], graceHits: [] };
        groups.set(key, group);
        const bucket = Math.round(position * 1000),
          bucketGroups = onsetBuckets.get(bucket) ?? [];
        bucketGroups.push(group);
        onsetBuckets.set(bucket, bucketGroups);
      }
      group.hits.push(hit);
    }
    for (const { hit, position } of graceHits) {
      const bucket = Math.round(position * 1000),
        candidates = [];
      for (let offset = -1; offset <= 1; offset++) candidates.push(...(onsetBuckets.get(bucket + offset) ?? []));
      const group = candidates
        .filter((candidate) => Math.abs(candidate.position - position) < 0.001)
        .sort((left, right) => Math.abs(left.position - position) - Math.abs(right.position - position))[0];
      group?.graceHits.push(hit);
    }
    const orderedOnsetsByBar = onsetGroupsByBar.map((groups) =>
      [...groups.values()].sort((left, right) => left.position - right.position),
    );
    const singleLine =
      exercise.staff_mode === 'single_line' &&
      hits.length > 0 &&
      hits.every((hit) => instrumentForHit(hit) === 'snare');
    const width = Math.max(280, element.clientWidth),
      availableWidth = Math.max(240, width - 28);
    const compactLandscape = window.innerHeight <= 600 && window.innerWidth > window.innerHeight;
    const scoreTopMargin = topMarginOverride || (compactLandscape ? 25 : SCORE_TOP_MARGIN),
      scoreBottomMargin = compactLandscape ? 7 : SCORE_BOTTOM_MARGIN;
    const renderer = new Renderer(element, Renderer.Backends.SVG);
    const notesMeta = [],
      firstNoteByRow = [],
      barLayouts = [],
      staves = [],
      barSlots = new Map(),
      barSlotBeats = new Map(),
      barSlotDurations = new Map(),
      beams = [],
      tuplets = [],
      eventHitsByNote = new Map();
    const firstStave = new Stave(14, scoreTopMargin, availableWidth);
    firstStave.setConfigForLines(Array.from({ length: 5 }, (_, index) => ({ visible: !singleLine || index === 2 })));
    firstStave
      .setBegBarType(BarlineType.NONE)
      .addClef('percussion')
      .addTimeSignature(`${exercise.meter_numerator}/${exercise.meter_denominator}`);
    const headerWidth = firstStave.getNoteStartX() - 14;
    const musicWidth = Math.max(120, availableWidth - headerWidth);
    const barsPerLine = 1;
    const barWidth = musicWidth / barsPerLine,
      lineCount = Math.ceil(barCount / barsPerLine);
    const viewportHeight = Math.max(0, element.clientHeight);
    const availableSystemHeight = Math.max(1, viewportHeight - scoreTopMargin - scoreBottomMargin);
    const minimumRowHeight = Math.max(compactLandscape ? 84 : 94, minimumRowHeightOverride);
    const targetSystems = Math.max(1, Math.min(lineCount, Math.floor(availableSystemHeight / minimumRowHeight) || 1));
    const fittedRowHeight = availableSystemHeight / targetSystems;
    const scoreRowHeight = Math.max(
      minimumRowHeight,
      Math.min(compactLandscape ? 118 : SCORE_ROW_HEIGHT, fittedRowHeight || SCORE_ROW_HEIGHT),
    );
    const height = scoreTopMargin + lineCount * scoreRowHeight + scoreBottomMargin;
    renderer.resize(width, height);
    const context = renderer.getContext(),
      systemBarCounts = [],
      systemWidths = [];
    const beamGroups =
      exercise.meter_numerator >= 6 && exercise.meter_numerator % 3 === 0
        ? [new Fraction(3, Math.max(1, exercise.meter_denominator))]
        : [new Fraction(1, Math.max(1, exercise.meter_denominator))];
    for (let row = 0; row < lineCount; row++) {
      const rowBarCount = Math.min(barsPerLine, barCount - row * barsPerLine),
        staveWidth = headerWidth + rowBarCount * barWidth;
      const stave = row === 0 ? firstStave : new Stave(14, scoreTopMargin + row * scoreRowHeight, staveWidth);
      if (row > 0) {
        stave.setConfigForLines(Array.from({ length: 5 }, (_, index) => ({ visible: !singleLine || index === 2 })));
        stave
          .setBegBarType(BarlineType.NONE)
          .addClef('percussion')
          .addTimeSignature(`${exercise.meter_numerator}/${exercise.meter_denominator}`);
      }
      if (row === lineCount - 1) stave.setEndBarType(BarlineType.END);
      stave.setWidth(staveWidth).setContext(context).draw();
      staves.push(stave);
      systemBarCounts.push(rowBarCount);
      systemWidths.push(staveWidth);
    }
    for (let bar = 0; bar < barCount; bar++) {
      const row = Math.floor(bar / barsPerLine),
        stave = staves[row];
      const firstLine = singleLine ? 2 : 0,
        lastLine = singleLine ? 2 : 4;
      const xStart = stave.getNoteStartX() + (bar % barsPerLine) * barWidth;
      barLayouts.push({
        index: bar,
        startBeat: bar * metersPerBar,
        endBeat: (bar + 1) * metersPerBar,
        row,
        xStart,
        xEnd: xStart + barWidth,
        y: stave.getY(),
        y1: stave.getYForLine(firstLine) - 12,
        y2: stave.getYForLine(lastLine) + 12,
      });
    }
    const rowTickablesByRow = [];
    for (let row = 0; row < lineCount; row++) {
      const firstBar = row * barsPerLine,
        lastBar = Math.min(barCount, firstBar + barsPerLine),
        rowTickables = [];
      for (let bar = firstBar; bar < lastBar; bar++) {
        const start = bar * metersPerBar,
          end = start + metersPerBar,
          slots = [];
        const ordered = orderedOnsetsByBar[bar];
        let cursor = start;
        for (let index = 0; index < ordered.length; index++) {
          const group = ordered[index],
            next = ordered[index + 1]?.position ?? end;
          if (group.position > cursor + 0.001) {
            for (const value of restValues(group.position - cursor)) {
              const rest = noteWithDuration(['b/4'], value, true);
              barSlotBeats.set(rest, cursor);
              barSlotDurations.set(rest, value);
              slots.push(rest);
              cursor += value;
            }
          }
          const keys = [...new Set(group.hits.map(pitchForHit))];
          // One sticking label per hand, anchored at that hand's own notehead, so
          // simultaneous foot/hand strokes (R/L/F annotations) keep every explicit
          // label instead of suppressing labels on mixed-hand chords.
          const handByHead = new Map();
          for (const hit of group.hits) {
            if (hit.hand !== 'R' && hit.hand !== 'L') continue;
            handByHead.set(hit.hand, keys.indexOf(pitchForHit(hit)));
          }
          const requestedDuration = Math.min(...group.hits.map((hit) => hit.notation_duration_beats || 0.25));
          const value = Math.min(requestedDuration, next - group.position, end - group.position);
          const note = noteWithDuration(keys, value);
          eventHitsByNote.set(note, group.hits);
          // Keep sticking below the staff so accents cannot displace individual hand labels.
          for (const [hand, headIndex] of handByHead)
            note.addModifier(
              new Annotation(handText(hand)).setVerticalJustification(STICKING_PLACEMENT).setFont('Inter', 11, '700'),
              Math.max(0, headIndex),
            );
          // Tag the accent glyph so theme CSS can colour it without per-frame work;
          // VexFlow renders articulations as plain text inside the notehead group.
          if (group.hits.some((hit) => hit.accent)) {
            note.rudimentAccent = new Articulation('a>').setPosition(3);
            note.addModifier(note.rudimentAccent, 0);
          }
          barSlotBeats.set(note, group.position);
          barSlotDurations.set(note, value);
          slots.push(note);
          for (const hit of group.hits) {
            const key = pitchForHit(hit),
              meta = {
                note,
                beat: hit.beat,
                notationBeat: group.position,
                durationBeats: value,
                hit,
                key,
                headIndex: Math.max(0, keys.indexOf(key)),
                authoredOrder: authoredOrderByHit.get(hit),
                row,
                bar,
              };
            notesMeta.push(meta);
            firstNoteByRow[row] ??= meta;
          }
          const ornamentHits = group.graceHits;
          if (ornamentHits.length) {
            const graceNotes = ornamentHits.map((hit) => {
              const key = pitchForHit(hit),
                graceNote = new GraceNote({
                  keys: [key],
                  duration: '16',
                  clef: 'percussion',
                  stemDirection: 1,
                  slash: true,
                });
              if (hit.hand === 'R' || hit.hand === 'L')
                graceNote.addModifier(
                  new Annotation(handText(hit.hand))
                    .setVerticalJustification(STICKING_PLACEMENT)
                    .setFont('Inter', 8, '600'),
                  0,
                );
              eventHitsByNote.set(graceNote, [hit]);
              const meta = {
                note: graceNote,
                beat: hit.beat,
                notationBeat: group.position,
                durationBeats: 0.125,
                hit,
                key,
                headIndex: 0,
                authoredOrder: authoredOrderByHit.get(hit),
                row,
                bar,
              };
              notesMeta.push(meta);
              firstNoteByRow[row] ??= meta;
              return graceNote;
            });
            const graceGroup = new GraceNoteGroup(graceNotes, false);
            if (graceNotes.length > 1) graceGroup.beamNotes();
            note.addModifier(graceGroup, 0);
          }
          cursor = group.position + value;
        }
        if (cursor < end - 0.001)
          for (const value of restValues(end - cursor)) {
            const rest = noteWithDuration(['b/4'], value, true);
            barSlotBeats.set(rest, cursor);
            barSlotDurations.set(rest, value);
            slots.push(rest);
            cursor += value;
          }
        barSlots.set(bar, slots);
        rowTickables.push(...slots);
        tuplets.push(...tupletsFor(slots).map((tuplet) => ({ element: tuplet, row })));
        beams.push(
          ...Beam.generateBeams(slots, { groups: beamGroups, stemDirection: 1 }).map((beam) => ({
            element: beam,
            row,
          })),
        );
      }
      rowTickablesByRow.push(rowTickables);
    }
    // A note whose MIDI gate actually overlaps the next stroke of the same pitch
    // is one sustained event, so it is engraved as a tie instead of a re-strike.
    // A gate that merely ends at the next onset is a normal repeated stroke and
    // deliberately produces no tie.
    const tiePairs = [];
    {
      const ticksPerBeat = Number(exercise.ticks_per_beat);
      if (Number.isFinite(ticksPerBeat) && ticksPerBeat > 0) {
        const lastByPitch = new Map();
        const ordered = [...notesMeta].sort((left, right) => left.beat - right.beat || left.row - right.row);
        for (const meta of ordered) {
          if (meta.hit.grace) continue;
          const previous = lastByPitch.get(meta.key);
          if (previous && meta.beat > previous.beat + 0.001 && previous.hit.raw_duration_ticks != null) {
            const gateEnd = previous.beat + previous.hit.raw_duration_ticks / ticksPerBeat;
            if (gateEnd > meta.beat + 0.001) tiePairs.push([previous, meta]);
          }
          lastByPitch.set(meta.key, meta);
        }
      }
    }
    // The engraved grid's resolution: the shortest duration any slot (note or
    // rest) is drawn with in this exercise. One subdivision of this resolution
    // is reserved as balanced spacing at each end of every bar's rhythmic area,
    // so equivalent bars share one beat-relative coordinate map.
    let gridPad = Infinity;
    for (const duration of barSlotDurations.values()) if (duration < gridPad) gridPad = duration;
    if (!Number.isFinite(gridPad) || gridPad <= 0) gridPad = 0;
    for (let row = 0; row < lineCount; row++) {
      const firstBar = row * barsPerLine,
        lastBar = Math.min(barCount, firstBar + barsPerLine),
        rowTickables = rowTickablesByRow[row];
      const voice = new Voice({ numBeats: (lastBar - firstBar) * metersPerBar, beatValue: 4 }).setStrict(false);
      voice.addTickables(rowTickables);
      new Formatter().joinVoices([voice]).format([voice], staves[row].getNoteEndX() - staves[row].getNoteStartX());
      // The clef and time signature are a separate introductory layout area: each
      // bar's rhythmic area runs from the header's glyph padding (just right of
      // the stave's note start) to the drawn closing barline, independent of the
      // formatter's note positions. The bar's beat map is linear in musical time
      // across that area, inset by one finest-subdivision (gridPad) at the start:
      // a uniform grid of equal-duration notes then gets identical leading,
      // inter-note and trailing gaps, the first onset keeps clear of the header,
      // and the playhead - which shares this exact map through positionAtBeat -
      // reaches the closing barline exactly at the bar's final beat. Rests,
      // syncopation, mixed durations and triplets all map proportionally because
      // placement depends only on musical time, never on note count.
      const stavePadding = Metrics.get('Stave.padding', 0);
      const noteStartX = staves[row].getNoteStartX();
      const rowRhythmicStart = noteStartX + stavePadding;
      const rowRhythmicEnd = staves[row].getX() + staves[row].getWidth();
      const rowRhythmicWidth = Math.max(1, rowRhythmicEnd - rowRhythmicStart);
      for (let bar = firstBar; bar < lastBar; bar++) {
        const layout = barLayouts[bar],
          slotIndex = bar - firstBar,
          barRhythmicWidth = rowRhythmicWidth / (lastBar - firstBar);
        const xStart = rowRhythmicStart + slotIndex * barRhythmicWidth;
        const xEnd = bar === lastBar - 1 ? rowRhythmicEnd : rowRhythmicStart + (slotIndex + 1) * barRhythmicWidth;
        layout.gridPad = gridPad;
        layout.beatWidth = Math.max(1, xEnd - xStart);
        layout.pixelsPerBeat = layout.beatWidth / (metersPerBar + gridPad);
        layout.xStart = xStart;
        layout.xEnd = xStart + layout.beatWidth;
        // VexFlow draws a note at tickContext.x + stave note start + Stave.padding
        // (see Note.getAbsoluteX), so the tick context must carry the desired
        // notehead centre relative to the stave's note start: subtract the note
        // start here for the drawn centres to land on the absolute linear beat
        // map anchored at the rhythmic area start. Any residual glyph-metrics
        // offset is absorbed by the post-draw correction.
        for (const slot of barSlots.get(bar) ?? []) {
          const tickContext = slot.getTickContext(),
            xShift = slot.getX() - tickContext.getX();
          const targetCenter = xStart + (gridPad + barSlotBeats.get(slot) - layout.startBeat) * layout.pixelsPerBeat;
          tickContext.setX(targetCenter - noteStartX - xShift - slot.getGlyphWidth() / 2 - stavePadding);
        }
      }
      // Wrap each row's engraved tickables in one group so the inter-system
      // clearance measurement reads one bbox per row instead of one per note.
      context.openGroup('score-system-row')?.setAttribute('data-system-row', String(row));
      voice.draw(context, staves[row]);
      for (const tickable of rowTickables)
        if (tickable.isRest?.()) tickable.getSVGElement?.()?.setAttribute('data-score-rest', 'true');
      context.closeGroup();
    }
    for (const [first, last] of tiePairs) {
      // A tie inside one system is drawn whole. Across a system break it becomes
      // two partial ties: the first reaches its stave's end and the second starts
      // at the next stave's tie start, which is how conventional engraving
      // carries a sustained note across a barline.
      const ties =
        first.row === last.row
          ? [
              new StaveTie({
                firstNote: first.note,
                lastNote: last.note,
                firstIndexes: [first.headIndex],
                lastIndexes: [last.headIndex],
              }),
            ]
          : [
              new StaveTie({ firstNote: first.note, firstIndexes: [first.headIndex] }),
              new StaveTie({ lastNote: last.note, lastIndexes: [last.headIndex] }),
            ];
      for (const tie of ties) {
        context.openGroup('score-tie')?.setAttribute('data-tie-from', first.hit.id ?? '');
        tie.setContext(context).draw();
        context.closeGroup();
      }
    }
    // Beams and tuplets are drawn after every voice is formatted; each row's
    // beams and tuplets share that row's wrapper group so inter-system clearance
    // stays a per-row measurement instead of a per-note one.
    const beamsByRow = Array.from({ length: lineCount }, () => []),
      tupletsByRow = Array.from({ length: lineCount }, () => []);
    for (const { element: beam, row } of beams) beamsByRow[row]?.push(beam);
    for (const { element: tuplet, row } of tuplets) tupletsByRow[row]?.push(tuplet);
    for (let row = 0; row < lineCount; row++) {
      if (!beamsByRow[row]?.length && !tupletsByRow[row]?.length) continue;
      context.openGroup('score-system-row')?.setAttribute('data-system-row', String(row));
      for (const beam of beamsByRow[row]) {
        beam.setContext(context).draw();
        beam.getSVGElement?.()?.setAttribute('data-system-row', String(row));
      }
      for (const tuplet of tupletsByRow[row]) {
        tuplet.setContext(context).draw();
        tuplet.getSVGElement?.()?.setAttribute('data-system-row', String(row));
      }
      context.closeGroup();
    }
    const svg = element.querySelector('svg');
    for (let row = 0; row < lineCount; row++) {
      const firstNote = firstNoteByRow[row],
        head = firstNote?.note.getSVGElement?.()?.querySelector('.vf-notehead > text');
      const bounds = head?.getBBox();
      if (!firstNote || !bounds) continue;
      const layout = barLayouts[firstNote.bar],
        target = layout.xStart + (layout.gridPad + firstNote.notationBeat - layout.startBeat) * layout.pixelsPerBeat;
      const correction = bounds.x + bounds.width / 2 - target;
      for (let bar = row * barsPerLine; bar < Math.min(barCount, (row + 1) * barsPerLine); bar++) {
        barLayouts[bar].xStart += correction;
        barLayouts[bar].xEnd += correction;
      }
    }
    for (let bar = 0; bar < barCount - 1; bar++) {
      if (barLayouts[bar].row !== barLayouts[bar + 1].row) continue;
      const stave = staves[barLayouts[bar].row],
        x = barLayouts[bar].xEnd - Math.min(12, barWidth * 0.06);
      const barline = document.createElementNS('http://www.w3.org/2000/svg', 'line');
      barline.setAttribute('class', 'score-barline');
      barline.setAttribute('x1', String(x));
      barline.setAttribute('x2', String(x));
      barline.setAttribute('y1', String(singleLine ? stave.getYForLine(2) - 9 : stave.getYForLine(0)));
      barline.setAttribute('y2', String(singleLine ? stave.getYForLine(2) + 9 : stave.getYForLine(4)));
      barline.setAttribute('stroke-width', '1.2');
      svg?.appendChild(barline);
    }
    for (let bar = 0; bar < barCount; bar++) {
      const stave = staves[barLayouts[bar].row],
        label = document.createElementNS('http://www.w3.org/2000/svg', 'text');
      const x = bar === 0 || bar % barsPerLine === 0 ? stave.getX() + 6 : barLayouts[bar].xStart - 8;
      label.setAttribute('class', 'score-measure-number');
      label.setAttribute('x', String(x));
      label.dataset.scoreBar = String(bar);
      label.setAttribute('y', String(stave.getYForLine(0) - 12));
      label.setAttribute('text-anchor', bar === 0 || bar % barsPerLine === 0 ? 'start' : 'end');
      label.setAttribute('font-family', 'Inter, sans-serif');
      label.setAttribute('font-size', '10');
      label.setAttribute('font-weight', '600');
      label.textContent = String(bar + 1);
      svg?.appendChild(label);
    }
    if (svg) {
      svg.setAttribute('role', 'group');
      svg.setAttribute('aria-label', `${exercise.title} percussion notation with sticking`);
      const highlights = document.createElementNS('http://www.w3.org/2000/svg', 'g');
      for (const bar of barLayouts) {
        const area = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
        area.setAttribute('class', 'score-bar-highlight');
        area.dataset.scoreBar = String(bar.index);
        const left = bar.index % barsPerLine === 0 ? 14 : Math.max(14, bar.xStart - 12),
          right = Math.min(width - 14, bar.xEnd);
        area.setAttribute('x', String(left));
        area.setAttribute('y', String(scoreTopMargin + bar.row * scoreRowHeight - 12));
        area.setAttribute('width', String(Math.max(0, right - left)));
        area.setAttribute('height', String(scoreRowHeight - 4));
        area.setAttribute('rx', '6');
        area.setAttribute('role', 'button');
        area.setAttribute('tabindex', bar.index === (focusBar ?? 0) ? '0' : '-1');
        area.setAttribute('aria-label', `Select bar ${bar.index + 1}`);
        area.addEventListener('keydown', (event) => {
          if (event.key === 'Enter' || event.key === ' ') {
            event.preventDefault();
            event.stopPropagation();
            scoreSelectionCallback?.(bar.index, event.shiftKey);
          } else if (['ArrowLeft', 'ArrowUp', 'ArrowRight', 'ArrowDown'].includes(event.key)) {
            event.preventDefault();
            event.stopPropagation();
            const direction = ['ArrowLeft', 'ArrowUp'].includes(event.key) ? -1 : 1;
            const next = highlights.children[Math.max(0, Math.min(barLayouts.length - 1, bar.index + direction))];
            if (next) {
              area.setAttribute('tabindex', '-1');
              next.setAttribute('tabindex', '0');
              next.focus();
            }
          }
        });
        highlights.appendChild(area);
      }
      svg.insertBefore(highlights, svg.firstChild);
      svg.addEventListener('click', (event) => {
        const point = svg.createSVGPoint(),
          matrix = svg.getScreenCTM();
        if (!matrix) return;
        point.x = event.clientX;
        point.y = event.clientY;
        const local = point.matrixTransform(matrix.inverse());
        const row = Math.floor((local.y - (scoreTopMargin - 12)) / scoreRowHeight);
        const bar = barLayouts.find(
          (item) =>
            item.row === row &&
            local.x >= (item.index % barsPerLine === 0 ? 14 : Math.max(14, item.xStart - 12)) &&
            local.x <= Math.min(width - 14, item.xEnd),
        );
        if (bar) scoreSelectionCallback?.(bar.index, event.shiftKey);
      });
    }
    if (svg) {
      svg.dataset.barsPerLine = String(barsPerLine);
      svg.dataset.staffLines = singleLine ? '1' : '5';
      svg.dataset.systemBarCounts = JSON.stringify(systemBarCounts);
      svg.dataset.systemWidths = JSON.stringify(systemWidths);
      svg.dataset.staffBounds = JSON.stringify(
        staves.map((stave) => ({
          top: stave.getYForLine(singleLine ? 2 : 0),
          bottom: stave.getYForLine(singleLine ? 2 : 4),
        })),
      );
      svg.dataset.systemRowHeight = String(scoreRowHeight);
      svg.dataset.systemCount = String(lineCount);
    }
    for (const meta of notesMeta) {
      const group = meta.note.getSVGElement?.();
      if (group) {
        const eventHits = eventHitsByNote.get(meta.note) ?? [meta.hit];
        group.dataset.beat = String(meta.beat);
        group.dataset.writtenDuration = writtenDuration(meta.durationBeats);
        group.dataset.systemRow = String(meta.row);
        group.dataset.scoreBar = String(meta.bar);
        group.dataset.dotted = String(durationSpec(meta.durationBeats)[2]);
        group.dataset.tuplet = String(durationSpec(meta.durationBeats)[3]);
        group.dataset.grace = String(Boolean(meta.hit.grace));
        group.dataset.accent = String(Boolean(meta.hit.accent));
        const accent = meta.note.rudimentAccent;
        if (accent)
          for (const text of group.querySelectorAll('.vf-notehead > text')) {
            if (text.textContent === accent.text) {
              text.classList.add('score-accent');
              break;
            }
          }
        group.dataset.midiNotes = eventHits.map((candidate) => candidate.note ?? 38).join(',');
        group.dataset.instruments = [...new Set(eventHits.map(instrumentForHit))].join(',');
        group.dataset.articulations = [...new Set(eventHits.map(articulationForHit))].join(',');
        group.classList.add('score-note');
        for (const [index, hit] of eventHits.entries()) {
          if (
            instrumentForHit(hit) !== 'open_hat' ||
            group.querySelector(`.open-hat-articulation[data-hit-index="${index}"]`)
          )
            continue;
          const key = pitchForHit(hit),
            headIndex = [...new Set(eventHits.map(pitchForHit))].indexOf(key);
          const head = group.querySelectorAll('.vf-notehead > text')[Math.max(0, headIndex)];
          const bounds = head?.getBBox();
          if (!bounds) continue;
          const open = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
          open.setAttribute('class', 'open-hat-articulation');
          open.dataset.hitIndex = String(index);
          open.setAttribute('cx', String(bounds.x + bounds.width / 2));
          open.setAttribute('cy', String(bounds.y - 5));
          open.setAttribute('r', '3.4');
          open.setAttribute('fill', 'none');
          open.setAttribute('stroke', 'currentColor');
          open.setAttribute('stroke-width', '1.3');
          group.appendChild(open);
        }
      }
    }
    // Tag every sticking label by hand so theme CSS can colour R and L
    // consistently across all bars, independent of accents. Annotations in this
    // score are exclusively sticking glyphs, and VexFlow nests grace-note
    // annotations inside the note group, so one pass covers every occurrence.
    if (svg)
      for (const text of svg.querySelectorAll('.vf-annotation > text')) {
        const hand = text.textContent;
        text.classList.add(hand === 'R' ? 'score-sticking-r' : hand === 'L' ? 'score-sticking-l' : 'score-sticking');
      }
    // Cache feedback DOM refs and notehead geometry so painting never queries
    // the score tree or forces SVG layout during hits.
    for (const meta of notesMeta) {
      const group = meta.note.getSVGElement?.();
      if (group) {
        const noteheads = group.querySelectorAll('.vf-notehead');
        const notehead = noteheads[meta.headIndex ?? 0] ?? noteheads[0];
        meta.group = group;
        meta.noteheads = noteheads;
        meta.notehead = notehead;
        if (notehead) notehead.dataset.authoredOrder = String(meta.authoredOrder);
        meta.headText = notehead?.querySelector(':scope > text') ?? null;
      }
      const head = meta.headText;
      if (!head) continue;
      try {
        const bounds = head.getBBox();
        meta.headBounds = {
          cx: bounds.x + bounds.width / 2,
          cy: bounds.y + bounds.height / 2,
          r: Math.max(6, bounds.width * 0.84),
        };
        const matrix = head.getCTM();
        meta.headCenterY = matrix
          ? matrix.b * (bounds.x + bounds.width / 2) + matrix.d * (bounds.y + bounds.height / 2) + matrix.f
          : bounds.y + bounds.height / 2;
      } catch {}
    }
    if (svg) {
      const textBaseline = (text) => {
        const matrix = text.getCTM(),
          x = Number(text.getAttribute('x')) || 0,
          y = Number(text.getAttribute('y')) || 0;
        return matrix ? matrix.b * x + matrix.d * y + matrix.f : y;
      };
      // Index the SVG once. Querying the complete score separately for every
      // system made this clearance check quadratic on long exercises (625 full
      // DOM scans for the 10,000-note benchmark).
      const stickingBaselines = Array.from({ length: lineCount }, () => []);
      for (const text of svg.querySelectorAll('.score-note .vf-annotation > text')) {
        const row = Number(text.closest('.score-note')?.dataset.systemRow);
        if (Number.isInteger(row) && stickingBaselines[row]) stickingBaselines[row].push(textBaseline(text));
      }
      // Content-aware inter-system clearance: instead of comparing sticking
      // baselines only against the next system's accents, measure the extent of
      // every glyph the next system actually engraves above its stave — each
      // row's wrapper group (notes, stems, beams, tuplets, measure numbers)
      // carries data-system-row, and the stave's own top line is the floor.
      // Sticking labels (including stacked simultaneous R/L labels, covered by
      // the maximum baseline) must clear the topmost of those glyphs.
      const contentTops = Array.from({ length: lineCount }, () => []);
      for (const group of svg.querySelectorAll('.vf-score-system-row')) {
        const row = Number(group.dataset.systemRow);
        if (!Number.isInteger(row) || !contentTops[row]) continue;
        try {
          contentTops[row].push(group.getBBox().y);
        } catch {}
      }
      for (const text of svg.querySelectorAll('.score-measure-number')) {
        const row = Math.floor(Number(text.dataset.scoreBar) / barsPerLine);
        if (!Number.isInteger(row) || !contentTops[row]) continue;
        try {
          contentTops[row].push(text.getBBox().y);
        } catch {}
      }
      for (let row = 0; row < lineCount; row++) contentTops[row].push(staves[row].getYForLine(singleLine ? 2 : 0));
      let shortfall = 0;
      if (lineCount > 1) {
        const stickingBottoms = stickingBaselines.map((baselines) =>
          baselines.length ? Math.max(...baselines) : null,
        );
        const clearances = stickingBottoms.slice(0, -1).map((bottom, row) => {
          if (bottom === null) return null;
          const tops = contentTops[row + 1];
          return tops.length ? Math.min(...tops) - bottom : null;
        });
        svg.dataset.systemMarkClearances = JSON.stringify(clearances);
        shortfall = Math.max(
          0,
          ...clearances.filter(Number.isFinite).map((clearance) => SYSTEM_MARK_BASELINE_CLEARANCE - clearance),
        );
      }
      // The SVG reserves room above the first stave too: stems, beams and
      // measure numbers engraved above the top line must not be clipped, so
      // content-aware spacing covers the top margin through the same pass.
      const topShortfall = Math.max(0, ...contentTops.flat().map((top) => -top));
      if ((shortfall > 0.5 || topShortfall > 0.5) && layoutPass < 2) {
        renderScore(
          exercise,
          shortfall > 0.5 ? Math.ceil(scoreRowHeight + shortfall) : minimumRowHeightOverride,
          layoutPass + 1,
          focusBar,
          topShortfall > 0.5 ? Math.ceil(scoreTopMargin + topShortfall) : topMarginOverride,
        );
        if (layoutPass === 0) performanceProfile.record('notation_render_ms', performance.now() - profileStart);
        return;
      }
    }
    const markers = document.createElementNS('http://www.w3.org/2000/svg', 'g');
    markers.id = 'unmatched-markers';
    markers.setAttribute('role', 'group');
    markers.setAttribute('aria-label', 'Unmatched physical strikes');
    svg?.appendChild(markers);
    const line = document.createElementNS('http://www.w3.org/2000/svg', 'line');
    line.id = 'playhead';
    line.setAttribute('x1', '0');
    line.setAttribute('x2', '0');
    line.setAttribute('class', 'playhead-line');
    svg?.appendChild(line);
    // The visible playhead is a composited HTML overlay above the engraved
    // score: mutating the SVG line's geometry every frame invalidated and
    // repainted the whole notation SVG. The hidden line above mirrors the
    // historical #playhead attributes/classes for tests and diagnostics, but
    // only while an opt-in diagnostic channel is enabled (see updateScore:
    // perfCounters, or the playhead-debug reference-overlay comparison);
    // normal playback leaves it untouched.
    const overlay = document.createElement('div');
    overlay.className = 'playhead-overlay';
    overlay.setAttribute('aria-hidden', 'true');
    element.appendChild(overlay);
    const noteByExpectedId = new Map(),
      noteByBeatInstrument = new Map(),
      notesByRow = Array.from({ length: lineCount }, () => []);
    for (const meta of notesMeta) {
      if (meta.hit?.id) noteByExpectedId.set(meta.hit.id, meta);
      noteByBeatInstrument.set(`${Number(meta.beat).toFixed(6)}|${instrumentForHit(meta.hit)}`, meta);
      notesByRow[meta.row]?.push(meta);
    }
    scoreData = {
      notes: notesMeta,
      notesByRow,
      noteByExpectedId,
      noteByBeatInstrument,
      headYCache: new WeakMap(),
      appliedExpectedJudgements: new Map(),
      appliedUnmatchedMarkers: new Map(),
      markerLayer: markers,
      staves,
      paintedGroups: new Set(),
      svg,
      playhead: line,
      playheadOverlay: overlay,
      totalBeats: barCount * metersPerBar,
      meter: metersPerBar,
      container: element,
      bars: barLayouts,
      viewportWidth: width,
      viewportHeight,
      rowHeight: scoreRowHeight,
      maxScroll: Math.max(0, height - viewportHeight),
      cameraY: element.scrollTop,
      preserveCameraBar: null,
      preserveViewportOnRewind: false,
      lastPlayheadRow: -1,
      lastPlayheadVisible: false,
      exercise,
      lastBeat: -Infinity,
      lastJudgements: [],
    };
    playheadDebug.attachContainer(element);
    if (scoreScrollContainer !== element) {
      scoreScrollContainer?.removeEventListener('scroll', onScoreScroll);
      element.addEventListener('scroll', onScoreScroll, { passive: true });
      scoreScrollContainer = element;
    }
    applySelectedBarRange();
    applyAdaptiveFocusBar();
    // A re-render rebuilds the score tree, so the repeated-target marker must
    // be re-engraved from its decision data; the target identity is unchanged.
    applyRepeatedTargetMarker(repeatedTarget);
    applyJudgements(previousJudgements);
    updateScore(previousBeat, null);
    if (focusBar !== null)
      svg?.querySelector(`.score-bar-highlight[data-score-bar="${focusBar}"]`)?.focus({ preventScroll: true });
    if (typeof ResizeObserver !== 'undefined') {
      scoreResizeObserver ??= new ResizeObserver((entries) => {
        const rect = entries[0]?.contentRect,
          observedWidth = rect?.width ?? scoreData.container?.clientWidth ?? 0,
          observedHeight = rect?.height ?? scoreData.container?.clientHeight ?? 0;
        if (
          scoreData.exercise &&
          (Math.abs(observedWidth - scoreData.viewportWidth) > 1 ||
            Math.abs(observedHeight - scoreData.viewportHeight) > 2)
        )
          renderScore(scoreData.exercise);
      });
      scoreResizeObserver.observe(element);
    }
    if (layoutPass === 0) performanceProfile.record('notation_render_ms', performance.now() - profileStart);
  }
  function positionAtBeat(beat) {
    const bars = scoreData.bars;
    if (!bars.length) return { x: 0, y: 0, row: 0, bar: 0 };
    const value = Math.max(0, Math.min(scoreData.totalBeats, beat));
    const index = Math.min(bars.length - 1, Math.floor(value / scoreData.meter));
    const bar = bars[index];
    // The playhead shares the notation's coordinate map exactly: each bar's
    // rhythmic area maps its beat span linearly, inset by the same gridPad
    // subdivision the engraved noteheads are placed with, so the playhead passes
    // through every notehead at its onset and reaches the closing barline at the
    // bar's final beat without ever leaving the system.
    const rel = Math.max(0, Math.min(bar.endBeat - bar.startBeat, value - bar.startBeat));
    const pad = bar.gridPad ?? 0;
    return {
      x:
        bar.xStart +
        (pad + rel) * (bar.pixelsPerBeat ?? (bar.beatWidth ?? 0) / Math.max(0.001, bar.endBeat - bar.startBeat)),
      y: bar.y,
      y1: bar.y1,
      y2: bar.y2,
      row: bar.row,
      bar: index,
    };
  }
  // Temporary opt-in comparison clock for diagnosing notation playhead motion.
  // It deliberately does not feed playback, scoring, feedback, or scrolling.
  const playheadDebug = {
    get enabled() {
      return diagnostics.referenceOverlay;
    },
    container: null,
    overlay: null,
    raf: 0,
    run: null,
    runId: 0,
    startedAt: performance.now(),
    frames: [],
    lastFrame: null,
    lastRendered: null,
    lastPaintRow: null,
    lastDatasetRow: null,
    lastDatasetWrite: 0,
    lastProjection: null,
    // Production transport-frame projection inputs for one animation frame:
    // the rAF timestamp the playhead was projected from, callback-time now,
    // the output-clock correlation source and residual, and the x the former
    // callback-time sampling would have presented. Written only while the
    // diagnostic is enabled; read by the next render in the same frame batch.
    observe(projection) {
      this.lastProjection = projection;
    },
    attachContainer(container) {
      // Attach unconditionally: the overlay is invisible unless a run is
      // active, and the diagnostic can be enabled at any time from Settings.
      if (!container) return;
      this.container = container;
      if (!container.style.position) container.style.position = 'relative';
      if (!this.overlay || !this.overlay.isConnected) {
        this.overlay = document.createElement('div');
        this.overlay.className = 'playhead-reference-overlay';
        this.overlay.setAttribute('aria-hidden', 'true');
      }
      if (this.overlay.parentNode !== container) container.appendChild(this.overlay);
      if (this.lastRendered) this.paint(this.lastRendered);
    },
    start({ options, offset, tempoMap, sourceBpm, tempoScale, runPerformance }) {
      this.pause();
      const countBeats = Math.max(0, Number(options.countInBeats) || 0);
      // Always remember the run so Settings can enable the reference overlay
      // mid-practice; only sample frames while the diagnostic is on.
      this.run = {
        options,
        visibleOffset: offset,
        initialBeat: offset - countBeats,
        baseBeat: offset,
        basePerformance: runPerformance,
        tempoMap,
        sourceBpm,
        tempoScale,
      };
      this.runId++;
      this.lastFrame = null;
      this.lastProjection = null;
      // Fresh measurement windows per run so HUD readings describe this run.
      playheadHud.reset();
      this.lastPaintRow = null;
      this.lastDatasetRow = null;
      this.lastDatasetWrite = 0;
      if (!this.enabled) return;
      this.raf = requestAnimationFrame((now) => this.frame(now));
    },
    pause() {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
      this.run = null;
      this.lastFrame = null;
      this.lastProjection = null;
    },
    hide() {
      this.lastRendered = null;
      this.overlay?.classList.remove('visible');
    },
    setTempo(bpm) {
      if (!this.run) return;
      const now = performance.now(),
        beat = this.beatAt(now);
      this.run.baseBeat = beat;
      this.run.basePerformance = now;
      this.run.tempoScale = bpm / this.run.sourceBpm;
    },
    // The scoring origin was reconciled with the output correlation: the
    // reference's wall-clock integration must follow the same origin or it
    // would manufacture a position error out of the correction (issue 347).
    reconcileOrigin(deltaMs) {
      if (!this.run || !Number.isFinite(deltaMs)) return;
      this.run.basePerformance += deltaMs;
    },
    beatAt(now) {
      const run = this.run;
      if (!run) return Number.NaN;
      let remaining = now - run.basePerformance,
        beat = run.baseBeat;
      let bpm = tempoAtBeat(beat, run.tempoMap, run.sourceBpm) * run.tempoScale;
      if (remaining <= 0) return Math.max(run.initialBeat, beat + (remaining * bpm) / 60000);
      for (const change of run.tempoMap) {
        if (change.beat <= beat) continue;
        const duration = ((change.beat - beat) * 60000) / bpm;
        if (remaining <= duration) return beat + (remaining * bpm) / 60000;
        remaining -= duration;
        beat = change.beat;
        bpm = change.bpm * run.tempoScale;
      }
      return beat + (remaining * bpm) / 60000;
    },
    displayBeat(beat) {
      const run = this.run,
        options = run.options,
        musicalBeat = Math.min(beat, options.totalBeats - 0.000001);
      const rangeStart = Number(options.displayRangeStart) || 0,
        rangeBeats = Math.max(0.001, Number(options.displayRangeBeats) || options.exerciseBeats);
      const rangePosition = (((musicalBeat - rangeStart) % rangeBeats) + rangeBeats) % rangeBeats;
      const bars = options.displayBars,
        barIndex = Math.floor(rangePosition / options.meter);
      return musicalBeat < run.visibleOffset
        ? -1
        : Array.isArray(bars) && bars.length
          ? Number(bars[Math.min(barIndex, bars.length - 1)]) * options.meter + rangePosition - barIndex * options.meter
          : rangeStart + rangePosition;
    },
    paint(rendered) {
      const overlay = this.overlay;
      if (!overlay) return;
      const { beat, position, visible, now } = rendered;
      // Same compositor discipline as the production playhead: geometry only at
      // row boundaries (WebKit freezes or re-rasters composited layers whose
      // geometry mutates every frame), transform per frame, and the diagnostic
      // data attributes at a low cadence - the reference must not disturb the
      // playback it measures. The in-memory trace keeps full frame resolution;
      // only the DOM mirror is throttled.
      if (position.row !== this.lastPaintRow) {
        overlay.style.top = `${position.y1}px`;
        overlay.style.height = `${Math.max(1, position.y2 - position.y1)}px`;
        this.lastPaintRow = position.row;
      }
      overlay.style.transform = `translate3d(${position.x}px,0,0)`;
      overlay.classList.toggle('visible', visible);
      if (position.row !== this.lastDatasetRow || now - this.lastDatasetWrite > 500) {
        this.lastDatasetRow = position.row;
        this.lastDatasetWrite = now;
        overlay.dataset.x = String(position.x);
        overlay.dataset.beat = String(beat);
        overlay.dataset.row = String(position.row);
        overlay.dataset.bar = String(position.bar);
      }
    },
    render(now) {
      if (!this.run) return;
      const beat = this.displayBeat(this.beatAt(now)),
        position = positionAtBeat(beat);
      const rendered = { beat, position, visible: beat >= 0 && beat <= scoreData.totalBeats, now };
      this.lastRendered = rendered;
      this.paint(rendered);
      const green = scoreData.playhead,
        greenX = green?.classList.contains('visible') ? Number(green.dataset.x) : Number.NaN;
      const previous = this.lastFrame,
        blueX = rendered.visible ? position.x : Number.NaN;
      const projection = this.lastProjection,
        projected = projection && Number.isFinite(projection.projectionMs);
      const callbackX = projected ? projection.callbackX : Number.NaN;
      const sample = {
        run: this.runId,
        timestamp_ms: now,
        elapsed_ms: now - this.startedAt,
        frame_interval_ms: previous ? now - previous.timestamp_ms : Number.NaN,
        green_x: greenX,
        blue_x: blueX,
        green_increment:
          previous && Number.isFinite(greenX) && Number.isFinite(previous.green_x)
            ? greenX - previous.green_x
            : Number.NaN,
        blue_increment:
          previous && Number.isFinite(blueX) && Number.isFinite(previous.blue_x) ? blueX - previous.blue_x : Number.NaN,
        position_error: Number.isFinite(greenX) && Number.isFinite(blueX) ? greenX - blueX : Number.NaN,
        green_row: green?.classList.contains('visible') ? Number(green.dataset.row) : Number.NaN,
        blue_row: rendered.visible ? position.row : Number.NaN,
        green_projection_ms: projected ? projection.projectionMs : Number.NaN,
        green_callback_delay_ms: projected ? projection.now - projection.projectionMs : Number.NaN,
        green_output_source: projected ? (projection.source === 'correlated' ? 1 : 0) : Number.NaN,
        green_output_residual_ms: projected ? projection.residualMs : Number.NaN,
        callback_sample_x: callbackX,
        callback_sample_error: Number.isFinite(greenX) && Number.isFinite(callbackX) ? greenX - callbackX : Number.NaN,
        // Beat-coordinate columns for the presentation-consistency analysis
        // (issue 382): the production playhead's rendered beat, this reference
        // projection's beat and the independent authoritative transport, all in
        // the same display coordinate. Diagnostic only.
        green_beat: green?.classList.contains('visible') ? Number(green.dataset.beat) : Number.NaN,
        blue_beat: rendered.visible ? beat : Number.NaN,
        transport_beat: audio.activeRun ? this.displayBeat(audibleBeat(audio.activeRun)) : Number.NaN,
      };
      // Bounded trace: an unbounded per-frame array grows for the whole session
      // and its GC pauses perturb the very pacing being measured.
      this.frames.push(sample);
      this.lastFrame = sample;
      if (this.frames.length > 4096) this.frames.splice(0, 1024);
    },
    frame(now) {
      if (!this.run) return;
      this.render(now);
      this.raf = requestAnimationFrame((next) => this.frame(next));
    },
    reset() {
      this.frames.length = 0;
      this.startedAt = performance.now();
      this.lastFrame = null;
    },
    snapshot() {
      const run = this.run,
        options = run?.options;
      const loopBeats = options ? Math.max(0.001, Number(options.displayRangeBeats) || options.exerciseBeats) : null;
      return {
        enabled: this.enabled,
        running: Boolean(run),
        loopBeats,
        frames: this.frames.map((frame) => ({ ...frame })),
      };
    },
    csv() {
      const columns = [
        'run',
        'timestamp_ms',
        'elapsed_ms',
        'frame_interval_ms',
        'green_x',
        'blue_x',
        'green_increment',
        'blue_increment',
        'position_error',
        'green_row',
        'blue_row',
        'green_projection_ms',
        'green_callback_delay_ms',
        'green_output_source',
        'green_output_residual_ms',
        'callback_sample_x',
        'callback_sample_error',
        'green_beat',
        'blue_beat',
        'transport_beat',
      ];
      const value = (item) => (Number.isFinite(item) ? String(item) : '');
      return `${columns.join(',')}\n${this.frames.map((frame) => columns.map((column) => value(frame[column])).join(',')).join('\n')}\n`;
    },
    export() {
      if (!this.enabled) return false;
      downloadText(this.csv(), 'rudiment-playhead-debug.csv', 'text/csv');
      return true;
    },
  };
  if (diagnostics.referenceOverlay)
    console.info('[Rudiment playhead debug] Blue reference enabled. Export with rudiment.exportPlayheadDebugCsv().');
  // Runtime application for the Settings drawer's diagnostic switches. Every
  // switch is reversible and nothing is persisted; `resetDiagnostics` restores
  // the URL-seeded defaults, which for a plain app load means normal operation.
  function setDiagnostic(name, value) {
    if (!Object.hasOwn(diagnosticsDefault, name)) return false;
    diagnostics[name] = Boolean(value);
    if (name === 'referenceOverlay') {
      if (diagnostics.referenceOverlay) document.documentElement.dataset.playheadDebug = '1';
      else delete document.documentElement.dataset.playheadDebug;
      if (diagnostics.referenceOverlay) {
        // Enabled mid-run: resume the reference sampling loop. The reference's
        // green side reads the hidden playhead line's mirror, which is not
        // written while its channels are disabled; force the geometry to
        // re-mirror on the next updateScore so the trace starts consistent.
        if (scoreData.playhead) scoreData.lastPlayheadRow = -1;
        if (playheadDebug.run && !playheadDebug.raf) {
          playheadDebug.lastFrame = null;
          playheadDebug.raf = requestAnimationFrame((now) => playheadDebug.frame(now));
        }
      } else {
        cancelAnimationFrame(playheadDebug.raf);
        playheadDebug.raf = 0;
        playheadDebug.hide();
      }
    }
    // The two metronome switches are independent enables. Switching the
    // master off clears only its own labels/current-dot state; the pulse
    // sub-toggle cancels its own compositor animations.
    if (name === 'metronomeVisual' && !diagnostics.metronomeVisual) visualMetronome.clearLabels();
    if (name === 'metronomePulses' && !diagnostics.metronomePulses) {
      const root = document.getElementById('visual-metronome');
      root?.querySelectorAll('.visual-metronome-beats i').forEach((dot) => {
        const glow = dot.firstElementChild;
        glow?.glowAnimation?.cancel();
        if (glow) glow.glowAnimation = null;
      });
      if (root) {
        delete root.dataset.pulse;
        delete root.dataset.scheduledAt;
      }
      visualMetronome.pending.length = 0;
    }
    if (name === 'perfCounters') {
      performanceProfile.enabled = diagnostics.perfCounters;
      if (!performanceProfile.enabled) {
        visualMetronome.pending.length = 0;
        visualMetronome.lastDiagnosticStep = null;
        const root = visualMetronome.metronomeRoot();
        if (root) {
          delete root.dataset.beat;
          delete root.dataset.step;
          delete root.dataset.pulse;
          delete root.dataset.scheduledAt;
        }
      }
      // The hidden playhead line is not written while its mirror is disabled;
      // force its geometry to re-mirror on the next updateScore when the
      // channel is re-enabled mid-session.
      if (performanceProfile.enabled && scoreData.playhead) scoreData.lastPlayheadRow = -1;
    }
    // The HUD shows whenever any measurement mode is active, so production
    // pacing can be measured with the reference overlay's visual overhead off.
    if (name === 'referenceOverlay' || name === 'perfCounters') playheadHud.syncVisibility();
    // Disposing the highway renderer stops its transport-frame updates, resize
    // observation and drawing; re-enabling restores the persisted display
    // preference. setHighwayMode is idempotent, so this is safe to run alongside
    // the UI's own mode effect.
    if (name === 'highwayDisabled') setHighwayMode(!diagnostics.highwayDisabled && savedHighwayMode());
    return true;
  }
  function resetDiagnostics() {
    for (const name of Object.keys(diagnosticsDefault)) setDiagnostic(name, diagnosticsDefault[name]);
  }
  function onScoreScroll(event) {
    if (scoreData.container === event.currentTarget) scoreData.cameraY = scoreData.container.scrollTop;
  }
  function cameraAtBeat(beat, position) {
    if (beat < 0 || position.row <= 0) return 0;
    // barsPerLine is always 1, so the row index is the bar index.
    const firstBarInRow = scoreData.bars[position.row] ?? scoreData.bars[position.bar] ?? scoreData.bars[0];
    const transitionBeats = Math.max(0.25, Math.min(1, scoreData.meter * 0.25));
    const linear = Math.max(0, Math.min(1, (beat - firstBarInRow.startBeat) / transitionBeats));
    // A musical-time smoothstep makes the page movement deterministic at every
    // refresh rate and settles the new system during its first beat.
    const eased = linear * linear * (3 - 2 * linear);
    const from = Math.min((position.row - 1) * scoreData.rowHeight, scoreData.maxScroll);
    const to = Math.min(position.row * scoreData.rowHeight, scoreData.maxScroll);
    return from + (to - from) * eased;
  }
  function scrollScoreToBeat(beat) {
    const { container, bars, rowHeight, maxScroll } = scoreData;
    if (!container || !bars.length) return;
    const position = positionAtBeat(beat);
    const target = Math.min(position.row * rowHeight, maxScroll);
    container.scrollTop = target;
    container.scrollLeft = 0;
    scoreData.cameraY = target;
    // The run's first score update occurs at the exact bar boundary. Preserve
    // this deliberate starting viewport through that bar instead of letting the
    // normal inter-system camera transition move it back one row.
    scoreData.preserveCameraBar = position.bar;
    scoreData.preserveViewportOnRewind = false;
  }
  function expectedJudgementKey(result) {
    return result.expected_id
      ? `id:${result.expected_id}`
      : `beat:${Number(result.expected_beat).toFixed(6)}|${result.instrument ?? ''}`;
  }
  // Feedback diagnostics for one projection. Counting only happens when
  // performance counters are enabled, so production painting stays allocation
  // free.
  let feedbackWrites = 0,
    feedbackGeometryFallbacks = 0,
    feedbackReused = 0;
  function countFeedbackWrite() {
    if (performanceProfile.enabled) feedbackWrites++;
  }
  function setFeedbackAttribute(element, name, value) {
    if (element.getAttribute(name) === value) return;
    element.setAttribute(name, value);
    countFeedbackWrite();
  }
  function setFeedbackDataset(element, name, value) {
    if (element.dataset[name] === value) return;
    element.dataset[name] = value;
    countFeedbackWrite();
  }
  function removeFeedbackDataset(element, name) {
    if (element.dataset[name] === undefined) return;
    delete element.dataset[name];
    countFeedbackWrite();
  }
  // Derive only what the notation feedback actually renders. A provisional
  // judgement can gain confirmation, event identity and a final score without
  // changing the halo, its colour or the text alternative; comparing those
  // visible fields avoids replacing nodes for a visually identical update.
  function visibleJudgement(result) {
    const judgement =
      result.judgement === 'on_time'
        ? result.excellent
          ? 'perfect'
          : 'good'
        : result.excellent
          ? 'perfect'
          : result.judgement;
    const hasOffset = judgement !== 'missed' && Number.isFinite(result.error_ms);
    return {
      judgement,
      halo: ['perfect', 'good', 'early', 'late'].includes(judgement),
      label: `${judgement.replace('_', ' ')}${hasOffset ? ` ${Number(result.error_ms) >= 0 ? '+' : ''}${Number(result.error_ms).toFixed(0)} milliseconds` : ''}`,
    };
  }
  // Compare the fields that affect notation feedback without serialising the
  // whole projection. Long sessions accumulate confirmed judgements, so avoiding
  // JSON.stringify here keeps each new hit O(fields) instead of O(JSON bytes).
  function sameVisibleJudgement(left, right) {
    if (left === right) return true;
    if (!left || !right) return false;
    const leftVisible = visibleJudgement(left),
      rightVisible = visibleJudgement(right);
    return leftVisible.judgement === rightVisible.judgement && leftVisible.label === rightVisible.label;
  }
  function noteForJudgement(result) {
    return (
      (result.expected_id && scoreData.noteByExpectedId?.get(result.expected_id)) ??
      scoreData.noteByBeatInstrument?.get(
        `${Number(result.expected_beat).toFixed(6)}|${result.instrument ?? 'snare'}`,
      ) ??
      scoreData.notes.find(
        (note) =>
          Math.abs(note.beat - result.expected_beat) < 0.001 &&
          (!result.instrument || instrumentForHit(note.hit) === result.instrument),
      )
    );
  }
  function clearExpectedJudgement(result, touchedGroups) {
    const meta = noteForJudgement(result),
      group = meta?.group ?? meta?.note.getSVGElement?.();
    if (!group) return;
    const noteheads = meta?.noteheads ?? group.querySelectorAll('.vf-notehead'),
      notehead = meta?.notehead ?? noteheads[meta?.headIndex ?? 0] ?? noteheads[0];
    if (noteheads.length <= 1) removeFeedbackDataset(group, 'judgement');
    if (notehead) {
      removeFeedbackDataset(notehead, 'judgement');
      if (notehead.hasAttribute('role')) {
        notehead.removeAttribute('role');
        countFeedbackWrite();
      }
      if (notehead.hasAttribute('aria-label')) {
        notehead.removeAttribute('aria-label');
        countFeedbackWrite();
      }
      const halo = notehead.querySelector('.judgement-halo');
      if (halo) {
        halo.remove();
        countFeedbackWrite();
      }
    }
    touchedGroups.add(group);
  }
  function paintExpectedJudgement(result, touchedGroups) {
    const meta = noteForJudgement(result),
      group = meta?.group ?? meta?.note.getSVGElement?.();
    if (!group) return;
    const visible = visibleJudgement(result);
    const noteheads = meta?.noteheads ?? group.querySelectorAll('.vf-notehead'),
      notehead = meta?.notehead ?? noteheads[meta?.headIndex ?? 0] ?? noteheads[0];
    if (noteheads.length <= 1) setFeedbackDataset(group, 'judgement', visible.judgement);
    if (notehead) {
      setFeedbackDataset(notehead, 'judgement', visible.judgement);
      setFeedbackAttribute(notehead, 'role', 'img');
      setFeedbackAttribute(notehead, 'aria-label', visible.label);
    }
    // A correction rewrites the existing halo's presentation through the
    // notehead dataset. Reuse the circle itself; only add or remove it when the
    // new judgement does or does not call for one.
    const halo = notehead?.querySelector(':scope > .judgement-halo');
    if (visible.halo && notehead) {
      if (!halo) {
        const bounds = meta?.headBounds;
        const head = meta?.headText ?? notehead.querySelector(':scope > text');
        if (bounds || head) {
          let cx, cy, r;
          if (bounds) {
            cx = bounds.cx;
            cy = bounds.cy;
            r = bounds.r;
          } else {
            if (performanceProfile.enabled) feedbackGeometryFallbacks++;
            const box = head.getBBox();
            cx = box.x + box.width / 2;
            cy = box.y + box.height / 2;
            r = Math.max(6, box.width * 0.84);
          }
          const circle = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
          circle.setAttribute('class', 'judgement-halo');
          circle.setAttribute('cx', String(cx));
          circle.setAttribute('cy', String(cy));
          circle.setAttribute('r', String(r));
          notehead.insertBefore(circle, head);
          countFeedbackWrite();
        }
      }
    } else if (halo) {
      halo.remove();
      countFeedbackWrite();
    }
    scoreData.paintedGroups?.add(group);
    touchedGroups.add(group);
  }
  function nearestNoteInRow(row, beat) {
    const notes = scoreData.notesByRow?.[row] ?? [];
    if (!notes.length) return null;
    let low = 0,
      high = notes.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (notes[middle].beat < beat) low = middle + 1;
      else high = middle;
    }
    const after = notes[Math.min(low, notes.length - 1)],
      before = notes[Math.max(0, low - 1)];
    return Math.abs(before.beat - beat) <= Math.abs(after.beat - beat) ? before : after;
  }
  function noteHeadY(meta, fallback) {
    if (Number.isFinite(meta?.headCenterY)) return meta.headCenterY;
    const head =
      meta?.headText ?? meta?.note.getSVGElement?.()?.querySelectorAll('.vf-notehead > text')[meta?.headIndex ?? 0];
    if (!head) return fallback;
    const cached = scoreData.headYCache?.get(head);
    if (Number.isFinite(cached)) return cached;
    if (performanceProfile.enabled) feedbackGeometryFallbacks++;
    const bounds = head.getBBox(),
      matrix = head.getCTM(),
      value = matrix
        ? matrix.b * (bounds.x + bounds.width / 2) + matrix.d * (bounds.y + bounds.height / 2) + matrix.f
        : fallback;
    scoreData.headYCache?.set(head, value);
    return value;
  }
  function unmatchedMarkerKey(result) {
    return (
      result.event_id ?? `${Number(result.actual_beat).toFixed(6)}|${result.judgement ?? ''}|${result.instrument ?? ''}`
    );
  }
  // An unmatched strike must appear at the position of the instrument actually
  // struck, not the nearest expected note: on a snare-only score a hi-hat error
  // has to sit at the hi-hat height even though no hi-hat note exists anywhere
  // in the written exercise. VexFlow engraves noteheads with
  // stave.getYForNote(VexFlow.keyProperties(key, clef).line), so computing the
  // marker the same way keeps marker and notation geometry in one coordinate
  // map, on the strike's own system row. A strike judged before any instrument
  // classification (no instrument field) keeps the historical nearest-note
  // anchoring.
  function instrumentStaffY(instrument, row) {
    const stave = scoreData.staves?.[row];
    if (!stave) return null;
    const key = instrumentStaffKeys[instrument];
    if (!key) return null;
    const props = VexFlow.keyProperties(key, 'percussion');
    return stave.getYForNote(props.line);
  }
  // Compare the fields an unmatched marker renders. A strike keeps its event
  // identity across provisional-to-confirmed updates, so a correction rewrites
  // one circle's attributes instead of recreating the layer.
  function sameUnmatchedMarker(left, right) {
    if (left === right) return true;
    if (!left || !right) return false;
    return (
      left.actual_beat === right.actual_beat &&
      left.judgement === right.judgement &&
      left.instrument === right.instrument &&
      left.event_id === right.event_id
    );
  }
  function layoutUnmatchedMarker(circle, result) {
    const position = positionAtBeat(result.actual_beat),
      staveY = instrumentStaffY(result.instrument, position.row);
    const y = staveY ?? noteHeadY(nearestNoteInRow(position.row, result.actual_beat), (position.y1 + position.y2) / 2);
    circle.setAttribute('cx', String(position.x));
    circle.setAttribute('cy', String(y));
    circle.dataset.beat = String(result.actual_beat);
    circle.dataset.systemRow = String(position.row);
    circle.dataset.judgement = result.judgement;
    circle.dataset.instrument = result.instrument ?? '';
    circle.setAttribute(
      'aria-label',
      `Unmatched ${instrumentMarkerLabel(result.instrument)} strike at beat ${Number(result.actual_beat).toFixed(2)}`,
    );
  }
  function createUnmatchedMarker(result) {
    const circle = document.createElementNS('http://www.w3.org/2000/svg', 'circle');
    circle.setAttribute('class', 'unmatched-hit-marker');
    circle.setAttribute('r', '4');
    layoutUnmatchedMarker(circle, result);
    return circle;
  }
  // Keyed unmatched-marker presentation: insert, rewrite in place or remove
  // only the markers the latest projection added, corrected or evicted, in
  // projection order. Two strikes within the same millisecond share an event
  // id, so keys carry the occurrence index among identical ids the keyed merge
  // keeps in the projection.
  function applyUnmatchedMarkers(judgements) {
    const markers = scoreData.markerLayer ?? scoreData.svg?.querySelector('#unmatched-markers');
    const applied = scoreData.appliedUnmatchedMarkers ?? new Map();
    scoreData.appliedUnmatchedMarkers = applied;
    if (!markers) {
      applied.clear();
      return;
    }
    const next = new Map(),
      order = [],
      seen = new Map();
    for (const result of judgements) {
      if (Number.isFinite(result.expected_beat) || !Number.isFinite(result.actual_beat)) continue;
      if (result.judgement !== 'extra' && result.judgement !== 'wrong_instrument') continue;
      const base = unmatchedMarkerKey(result),
        occurrence = seen.get(base) ?? 0;
      seen.set(base, occurrence + 1);
      const key = `${base}#${occurrence}`;
      if (next.has(key)) continue;
      next.set(key, result);
      order.push(key);
    }
    for (const [key, entry] of applied)
      if (!next.has(key)) {
        entry.circle.remove();
        applied.delete(key);
      }
    for (const key of order) {
      const result = next.get(key),
        entry = applied.get(key);
      if (entry) {
        if (!sameUnmatchedMarker(entry.result, result)) {
          layoutUnmatchedMarker(entry.circle, result);
          entry.result = result;
        }
      } else {
        applied.set(key, { result, circle: createUnmatchedMarker(result) });
      }
    }
    let index = 0;
    for (const key of order) {
      const circle = applied.get(key).circle,
        child = markers.children[index];
      if (child !== circle) markers.insertBefore(circle, child ?? null);
      index++;
    }
    // The keyed map must mirror the layer it was built from. If the DOM ever
    // holds content the diff cannot account for, restore visual equivalence
    // with one batched reorder of the reused circles instead of leaving a
    // stale or duplicated marker behind.
    if (markers.children.length !== order.length) {
      markers.replaceChildren(...order.map((key) => applied.get(key).circle));
    }
  }
  function applyJudgements(judgements) {
    if (!diagnostics.visualFeedback) return;
    if (judgements === scoreData.lastJudgements) return;
    const profileStart = performanceProfile.enabled ? performance.now() : 0;
    feedbackWrites = 0;
    feedbackGeometryFallbacks = 0;
    feedbackReused = 0;
    scoreData.lastJudgements = judgements;
    const previous = scoreData.appliedExpectedJudgements ?? new Map(),
      next = new Map(),
      touchedGroups = new Set();
    for (const result of judgements)
      if (Number.isFinite(result.expected_beat)) next.set(expectedJudgementKey(result), result);
    for (const [key, result] of previous) {
      const current = next.get(key);
      if (!current) {
        clearExpectedJudgement(result, touchedGroups);
        continue;
      }
      // Confirmation and final scores can change without changing the visible
      // halo or text alternative. Skip those projections entirely; a real
      // correction repaints in place so its halo node is reused.
      if (sameVisibleJudgement(current, result)) {
        if (performanceProfile.enabled) feedbackReused++;
        continue;
      }
      paintExpectedJudgement(current, touchedGroups);
    }
    for (const [key, result] of next) if (!previous.has(key)) paintExpectedJudgement(result, touchedGroups);
    scoreData.appliedExpectedJudgements = next;
    applyUnmatchedMarkers(judgements);
    performanceProfile.record('feedback_paint_work_ms', performance.now() - profileStart);
    performanceProfile.record('feedback_visible_mutations', feedbackWrites);
    performanceProfile.record('feedback_geometry_fallbacks', feedbackGeometryFallbacks);
    performanceProfile.record('feedback_reused_judgements', feedbackReused);
  }
  function updateScore(beat, judgements, loopAware = false) {
    const profileStart = performanceProfile.enabled ? performance.now() : 0;
    const hasJudgements = Array.isArray(judgements);
    const { notes, svg, container } = scoreData;
    if (!svg || !notes.length) return;
    // Keep playhead/scroll work on the transport frame. Feedback painting is
    // coalesced to a frame-aligned fence and applied in a task after that
    // frame's rendering steps, so its SVG mutations and layout reads do not
    // extend the animation-frame callback batch that must be followed by
    // rendering steps (see queueScoreFeedback).
    if (hasJudgements) queueScoreFeedback(judgements);
    const previousBeat = scoreData.lastBeat;
    const position = positionAtBeat(beat),
      playhead = scoreData.playhead;
    const rewound = beat >= 0 && previousBeat >= 0 && beat < previousBeat - 0.001;
    // Reading layout after mutating the score forces a synchronous SVG layout
    // on every frame. Only a rewind needs to inspect the actual viewport.
    const targetAlreadyVisible =
      rewound &&
      position.y1 >= container.scrollTop - 1 &&
      position.y2 <= container.scrollTop + scoreData.viewportHeight + 1;
    const previousBar = previousBeat >= 0 ? Math.floor(Math.max(0, previousBeat - 0.000001) / scoreData.meter) : -1;
    if (
      rewound &&
      (loopAware || scoreData.preserveViewportOnRewind) &&
      (previousBar === position.bar || targetAlreadyVisible)
    )
      scoreData.preserveCameraBar = position.bar;
    if (beat >= 0) scoreData.preserveViewportOnRewind = false;
    scoreData.lastBeat = beat;
    if (playhead) {
      // The overlay is the visible playhead: only its transform changes per
      // frame, so the compositor moves it without repainting the score SVG.
      // The hidden SVG line is a diagnostic mirror only: the browser
      // performance-correctness suite samples data-beat per frame as the
      // notation view's timeline readout, tests observe x1/x2, data-x,
      // data-row and data-bar, and the playhead-debug comparison channel reads
      // it as the production "green" side of its wall-clock trace. It paints
      // nothing (CSS visibility), so its attributes are written only while one
      // of the opt-in diagnostic channels is enabled; normal playback performs
      // no hidden SVG mutations at all.
      const mirror = performanceProfile.enabled || diagnostics.referenceOverlay;
      if (mirror) {
        playhead.setAttribute('x1', String(position.x));
        playhead.setAttribute('x2', String(position.x));
        playhead.dataset.x = String(position.x);
        playhead.dataset.beat = String(beat);
      }
      const overlay = scoreData.playheadOverlay;
      if (position.row !== scoreData.lastPlayheadRow) {
        // WebKit freezes composited layers whose geometry mutates every frame;
        // write overlay geometry only at row boundaries and transform per frame.
        if (mirror) {
          playhead.setAttribute('y1', String(position.y1));
          playhead.setAttribute('y2', String(position.y2));
          playhead.dataset.row = String(position.row);
        }
        if (overlay) {
          overlay.style.top = `${position.y1}px`;
          overlay.style.height = `${Math.max(1, position.y2 - position.y1)}px`;
        }
        scoreData.lastPlayheadRow = position.row;
      }
      if (mirror && playhead.dataset.bar !== String(position.bar)) playhead.dataset.bar = String(position.bar);
      if (overlay) overlay.style.transform = `translate3d(${position.x}px,0,0)`;
      const visible = beat >= 0 && beat <= scoreData.totalBeats;
      if (visible !== scoreData.lastPlayheadVisible) {
        if (mirror) playhead.classList.toggle('visible', visible);
        overlay?.classList.toggle('visible', visible);
        scoreData.lastPlayheadVisible = visible;
      } else if (mirror && playhead.classList.contains('visible') !== visible) {
        // The channel was re-enabled mid-session: heal the mirror's class
        // without disturbing the overlay's own toggle bookkeeping.
        playhead.classList.toggle('visible', visible);
      }
    }
    if (beat >= 0) {
      const preservedBar = scoreData.preserveCameraBar;
      const stillPreserving =
        preservedBar !== null &&
        (position.bar === preservedBar || beat <= (preservedBar + 1) * scoreData.meter + 0.001);
      // A scroll listener tracks a deliberate seek's viewport without reading
      // layout on every ordinary playback frame. The diagnostic switch keeps
      // the camera fixed so per-frame scroll work can be isolated.
      if (diagnostics.autoScroll && !stillPreserving) {
        scoreData.preserveCameraBar = null;
        const cameraY = cameraAtBeat(beat, position);
        if (Math.abs(cameraY - scoreData.cameraY) > 0.05) {
          container.scrollTop = cameraY;
          scoreData.cameraY = cameraY;
        }
      }
    }
    performanceProfile.record('score_update_ms', performance.now() - profileStart);
  }
  function cancelQueuedScoreFeedback() {
    if (pendingScoreFeedbackFrame) cancelAnimationFrame(pendingScoreFeedbackFrame);
    pendingScoreFeedbackFrame = 0;
    if (pendingScoreFeedbackTask) {
      clearTimeout(pendingScoreFeedbackTask);
      pendingScoreFeedbackTask = 0;
    }
    pendingScoreFeedback = null;
  }
  function flushScoreFeedback() {
    cancelQueuedScoreFeedback();
    const pending = pendingScoreFeedback;
    pendingScoreFeedback = null;
    if (pending && scoreData.svg && scoreData.notes.length) applyJudgements(pending);
  }
  function applyPendingScoreFeedback() {
    pendingScoreFeedbackTask = 0;
    const pending = pendingScoreFeedback;
    pendingScoreFeedback = null;
    if (pending && scoreData.svg && scoreData.notes.length) applyJudgements(pending);
  }
  function queueScoreFeedback(judgements) {
    if (!Array.isArray(judgements)) return;
    if (!diagnostics.visualFeedback) return;
    // A scoring update is a replacement projection, not an append-only event:
    // a later hit may correct an earlier provisional match. Retain only the
    // newest projection when several MIDI messages arrive in one browser turn.
    pendingScoreFeedback = judgements;
    if (pendingScoreFeedbackFrame) return;
    pendingScoreFeedbackFrame = requestAnimationFrame(() => {
      pendingScoreFeedbackFrame = 0;
      // Two-stage fence: the rAF only coalesces to the frame boundary and
      // verifies a frame is imminent; the paint itself is re-scheduled as a
      // macrotask so it runs after THIS rendering opportunity's style, layout
      // and paint steps complete. A feedback rAF callback would otherwise run
      // inside the same callback batch as the transport frame, ahead of that
      // batch's rendering steps, and its SVG mutations plus getBBox/getCTM
      // layout reads would extend the same frame's critical path - delaying
      // the very paint the playhead commit was written for. Painting from the
      // task instead lands the work in the interval after that opportunity's
      // rendering steps and before the next frame. The mutation is presented
      // on the following frame at the earliest; neither the rAF nor the
      // timeout is a presentation fence, and the compositor may lag both.
      // Newest-projection coalescing is preserved: a projection that arrives
      // between the fence and the task replaces the pending one before the
      // task drains it, so no intermediate feedback can go stale on screen.
      if (!pendingScoreFeedback) return;
      pendingScoreFeedbackTask = setTimeout(applyPendingScoreFeedback, 0);
    });
  }
  function clearScoreFeedback(preserveViewport = false) {
    cancelQueuedScoreFeedback();
    const empty = [];
    if (diagnostics.visualFeedback) {
      const painted = scoreData.paintedGroups ?? new Set();
      for (const group of painted) {
        delete group.dataset.judgement;
        group.classList.remove('excellent-flash');
        for (const head of group.querySelectorAll('.vf-notehead')) {
          delete head.dataset.judgement;
          head.removeAttribute('role');
          head.removeAttribute('aria-label');
          head.querySelector('.judgement-halo')?.remove();
        }
      }
      painted.clear();
    }
    scoreData.lastJudgements = empty;
    scoreData.appliedExpectedJudgements = new Map();
    (scoreData.markerLayer ?? scoreData.svg?.querySelector('#unmatched-markers'))?.replaceChildren();
    scoreData.appliedUnmatchedMarkers = new Map();
    if (preserveViewport) {
      scoreData.cameraY = scoreData.container.scrollTop;
      scoreData.preserveViewportOnRewind = true;
      return;
    }
    scoreData.lastBeat = -Infinity;
    scoreData.preserveCameraBar = null;
    scoreData.preserveViewportOnRewind = false;
    scoreData.cameraY = 0;
    scoreData.container.scrollTop = 0;
    scoreData.container.scrollLeft = 0;
    updateScore(-99, empty);
    playheadDebug.hide();
  }
  function clearScoreFeedbackPreserveViewport() {
    clearScoreFeedback(true);
  }

  return {
    positionAtBeat,
    playheadDebug,
    setDiagnostic,
    resetDiagnostics,
    renderScore,
    setSelectedBars,
    setAdaptiveFocusBar,
    setRepeatedTarget,
    bindScoreSelection,
    scrollScoreToBeat,
    updateScore,
    queueScoreFeedback,
    flushScoreFeedback,
    clearScoreFeedback,
    clearScoreFeedbackPreserveViewport,
  };
}
