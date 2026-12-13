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

Startup reads the `sessions` store in key-ordered pages of 20
(`loadSessionPage`) instead of one `getAll`. Each page is a small JS array; every
record is deserialised, compacted and dropped before the next one, so legacy
inline detail is never materialised for the whole store at once. Full detail is
loaded on demand (`loadSessionDetail`) and joined back for **Export JSON**,
which keeps its existing record shape.

## Compatibility and retention

- An existing version 2 database is upgraded in place to version 3, which only
  adds the `sessionDetails` store; every existing session record is preserved.
  Browser coverage seeds a v2 database, loads the app and asserts the stored
  session is still readable after the upgrade.
- Existing records are preserved exactly as they are in IndexedDB. Records
  written before this change still carry their detail inline; they are read a
  page at a time, their aggregates are derived once, and the inline detail is
  dropped from the in-memory copy only, so startup stays bounded while export
  still reads the original embedded fields. No record or field is deleted.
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

That is a ~99.3% reduction for the representative run, and the startup working
set for 1,000 stored sessions stays well under 4 MiB (asserted by the test)
instead of growing with every hit of every historical run.

## Startup memory bound (measured)

The browser test `startup pages 1,000 mixed sessions and bounds legacy inline
detail` seeds **1,000 synthetic sessions through the real IndexedDB store** -
500 legacy records with 40 observed hits and 40 results inline, plus 500 compact
records - reloads the app and drives the real startup load path. It reads
`rudiment.sessionLoadStats()` after the load completes.

Peak is measured with a deterministic, documented proxy: the per-hit weights
from the original investigation (`estimateDetailBytes`, 525 B per observed hit
and 377 B per notated result). The proxy is computed from the actual stored
records as each page is read, so it reports how much inline detail is held at
once, not how much exists. Retained memory is proxied by serialising each stored
record with its detail stripped (the compact shape the app keeps in memory).

| Measure                                    | Result                        |
| ------------------------------------------ | ----------------------------- |
| Sessions loaded                            | 1,000                         |
| Page size / peak raw records held          | 20                            |
| Total inline detail in the store           | 18,040,000 B (~17.2 MiB)      |
| Peak inline detail held at once            | 721,600 B (~0.69 MiB)         |
| Peak as a share of the store               | ~4% (25x lower)               |
| Retained compact history                   | 546,500 B (~0.52 MiB)         |

So startup peak is bounded by one page (`20 x` the largest record) rather than
by the whole store, and retained memory is the compact records only. The legacy
records' detail remains in the store (the test asserts all 500 are still inline)
and export still reads it; nothing is migrated or deleted.
