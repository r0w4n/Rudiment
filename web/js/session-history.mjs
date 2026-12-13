// Session history is persisted in two parts: a compact record that every view
// can render, and the large per-hit detail that only export needs. Keeping the
// split here makes it testable without a browser or IndexedDB.

// Per-hit weights measured independently in issue 380's investigation. They
// only feed a deterministic proxy for how much legacy per-hit detail is held in
// memory at once; storage and scoring never read them.
export const OBSERVED_HIT_BYTES = 525;
export const RESULT_NOTE_BYTES = 377;

/** Deterministic proxy for the per-hit detail still inlined in a record. */
export function estimateDetailBytes(record) {
  const observed = record?.observed?.length ?? 0;
  const results = record?.summary?.results?.length ?? 0;
  return observed * OBSERVED_HIT_BYTES + results * RESULT_NOTE_BYTES;
}

/** Split a full session record into its compact index and per-hit detail. */
export function splitSessionRecord(record) {
  const { observed = [], summary = {}, ...metadata } = record;
  const { results = [], ...summaryAggregates } = summary;
  return {
    session: { ...metadata, observed: [], summary: { ...summaryAggregates, results: [] } },
    detail: { id: record.id, observed, results },
  };
}

/**
 * Rejoin a stored session with its detail. Legacy records that still carry the
 * detail inline (or have no detail record) keep working unchanged.
 */
export function joinSessionRecord(session, detail) {
  const observed = detail?.observed ?? session.observed ?? [];
  const results = detail?.results ?? session.summary?.results ?? [];
  return { ...session, observed, summary: { ...session.summary, results } };
}
