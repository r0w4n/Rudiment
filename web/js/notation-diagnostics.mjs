/**
 * @param {any[]} rowTickables
 */
export function annotateRowTickables(rowTickables) {
  for (const tickable of rowTickables) {
    const group = tickable.getSVGElement?.();
    if (!group) continue;
    group.setAttribute('data-vex-beats', String(tickable.getTicks().value() / 4096));
    if (tickable.isRest?.()) group.setAttribute('data-score-rest', 'true');
  }
}

/**
 * @param {any} svg
 * @param {number} lineCount
 * @param {any[]} notesMeta
 */
export function annotateSvg(svg, lineCount, notesMeta) {
  svg.dataset.systemCount = String(lineCount);
  svg.dataset.graceNoteCount = String(notesMeta.filter((meta) => meta.hit.grace).length);
}
