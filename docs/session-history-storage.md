# Session history storage (issue 380)

## Why

Every completed performance used to append one `SessionRecord` that carried
both the raw observed hits and the full `SessionSummary` result list. History is
append-only, so a long-running player accumulated megabytes of duplicated
per-hit detail even though the statistics, recent-session, comparison and
result views only read a handful of aggregates from it. Loading every record at
startup materialised all of that detail in memory.

## Layout

History is now stored in two IndexedDB stores inside the existing `rudiment`
database (schema version 3):

| Store            | Key  | Contents                                                                                                                                               |
| ---------------- | ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `sessions`       | `id` | Compact record: identity, tempo, scoring metadata, the summary aggregates and `SessionAggregates`. `observed` is empty and `summary.results` is empty. |
| `sessionDetails` | `id` | The per-hit detail: `observed` hits and the full `summary.results` list.                                                                               |

`SessionAggregates` (`perfect`, `good`, `early`, `late`, `mastery`, `stars`) is
computed once in Rust from the complete summary when the run finishes. Every
view that previously derived those values from `summary.results` now reads the
aggregates, falling back to the inline detail when an older record has none, so
the rendered values are unchanged.

Startup reads only the compact store. Full detail is loaded on demand
(`loadSessionDetail`) and joined back for **Export JSON**, which keeps its
existing record shape.

Startup pages the store instead of calling `getAll`: it reads the (tiny) key
list once and fetches 20 records at a time (`loadSessionKeys` /
`loadSessionsByKeys`). A record written before the split still carries its
per-hit arrays inline, so loading everything at once would materialise the whole
history before `SessionRecord::into_compact` could drop the detail. Paging keeps
the peak bounded by the batch size plus the retained compact history, while the
stored legacy detail is untouched and export still reads it.

## Compatibility and retention

- An existing version 2 database is upgraded in place to version 3, which only
  adds the `sessionDetails` store; every existing session record is preserved.
  Browser coverage seeds a v2 database, loads the app and asserts the stored
  session is still readable after the upgrade.
- Existing records are preserved exactly as they are in IndexedDB. Records
  written before this change still carry their detail inline; on load their
  aggregates are derived once and the inline detail is dropped from the
  in-memory copy only, so startup stays bounded while export still reads the
  original embedded fields. No record or field is deleted.
- New records keep their detail in `sessionDetails`, so it is still available
  for export and future features.
- Clearing history now clears both stores.
- Retention/pruning of old sessions is deliberately **not** implemented here.
  It remains an explicit product decision; this change only removes redundant
  in-memory duplication.

## Measured size

The Rust test `compact_history_record_materially_shrinks_size_and_preserves_views`
serialises a representative 200-note run (200 results plus 200 observed hits)
with the same JSON encoding used for persistence:

| Form                                 | Serialised size       |
| ------------------------------------ | --------------------- |
| Full record (before)                 | 80,821 B              |
| Compact stored record (after)        | 555 B                 |
| 1,000 compact sessions at startup    | 555,000 B (~0.53 MiB) |
| 1,000 full sessions (for comparison) | ~80.8 MB              |

That is a ~99.3% reduction for the representative run. The Rust test measures
the serialised working set of the retained compact records; it is not a heap
measurement.

Actual startup memory is measured by the browser test
`startup memory stays bounded for 1,000 stored sessions` in
`tests/e2e/rudiment.spec.ts`. It seeds 1,000 version-2 records whose per-hit
detail is still inline in the `sessions` store, drives the real application load
path, samples `Runtime.getHeapUsage` throughout, and asserts that peak heap
growth stays under 32 MiB and that the retained heap after a forced GC stays
under 8 MiB. Current runs measure roughly 17-20 MiB peak and about 5 MiB
retained. The peak includes allocations V8 has not collected yet; the retained
figure is what the loaded history actually holds. Because the records are not
pre-compacted, the measurement covers the legacy inline-detail case as well as
the paged read.
