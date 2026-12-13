// Session history is persisted in two parts: a compact record that every view
// can render, and the large per-hit detail that only export needs. Keeping the
// split here makes it testable without a browser or IndexedDB.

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
