# ADR-0006: Model reading position as a core value object (ReadingProgress)

- Status: Accepted
- Decided: 2026-06-02
- Related: [ADR-0002](0002-layered-two-crate-architecture.md) (layered two-crate architecture / core↔UI boundary), [ADR-0005](0005-settings-persistence.md) (versioned JSON persistence)

## Context

The one durable fact the app records is how far the reader got in a book. Before #60 this fact was
three bare `usize`s scattered across layers — `Book.last_page` / `Book.page_count` (core),
`ViewerState.index` (UI), and a `last_page / total` progress derivation duplicated as the
`progress_fraction` free function in the UI crate (`library_model.rs`) — plus the open-time
resume/back-fill RULE living in the UI composition root (`main.rs` `open_and_present`, now `app::OpenBookUseCase::run`). The
`total == 0` unknown-sentinel guard and the 1-based display offset were re-derived at each call
site; a domain rule (idempotent register + guarded page-count back-fill + resume lookup) sat in the
presentation layer.

## Decision

> Note: the Decision 1 derivation formulas were amended in 2026-07 (Alternative (C) adopted) —
> see the Amendment section at the end of this record.

Name the fact, give it one home, and lift the open-time rule into the domain aggregate.

1. **Name the fact as a core value object.** `ReadingProgress { reached, total }` (now
   `{ last_viewed, total }`) (immutable, `Copy`, headless core) owns the derivation in ONE place —
   `current()` (1-based, saturating), `fraction()` (`0.0..=1.0`, `total == 0 → 0.0` (now
   `total <= 1 → 0.0`; see Amendment), overshoot clamps), and `is_unread()` (never shipped; now
   `is_at_start()`). Both the carousel and the resume path consume it via `Book::progress()`.
2. **It is TRANSIENT — never serialized.** `library.json` keeps only the bare `last_page` +
   `page_count` fields (LIBRARY_VERSION stays 1), guarded by a serde-shape regression test.
3. **Move the open-time domain rule into the `Library` aggregate** as
   `register_opened(canonical, page_count) -> OpenRegistration { resume, count_changed }`, so
   `main.rs` no longer holds the idempotent-add / `page_count > 0` sentinel guard / resume lookup.

## Alternatives considered

- **(A) Keep the free-function derivation (`progress_fraction`) in the UI crate.** Rejected: it
  duplicates the guard, doesn't own `current`, lives at the wrong altitude (UI), and the resume path
  can't share it.
- **(B) Introduce a project-wide `PageIndex(usize)` newtype** across `spread.rs` / `cache.rs` /
  `ViewerState`. Rejected/deferred (tracked as a separate deferred issue): large blast radius for
  little proven bug-removal; any newtype use is confined to `ReadingProgress` internals for now.
- **(C) Redefine the persisted fact** from "leading page of the last-viewed spread" to "furthest
  page seen". Rejected for THIS decision: out of scope; #60 only NAMES the existing fact, it does not
  change its semantics (documented on the type) (now ADOPTED by issue #454; see Amendment).

## Consequences

### Positive
- Single source of truth for the `total == 0` guard (now `total <= 1`) / 1-based offset / overshoot
  clamp; the resume + carousel can't drift.
- The domain rule is unit-testable in headless core without the UI.
- The core↔UI boundary is tightened: no domain rule remains in the composition root.

### Costs / trade-offs accepted
- `register_opened` does two short linear scans over the small shelf (`set_page_count` + resume
  `find`).
- `ReadingProgress` permits `reached > total` (now `last_viewed > total - 1`) (a stale position past
  a shrunken book) and tolerates it via the clamp rather than rejecting it at construction.
- Persisted semantics remain mode-dependent ("leading-of-last-spread") — a known, documented
  deferral (now RESOLVED by the final-page exception; see Amendment).

## Implementation notes (as-built deltas)

- **No user-visible behavior change**: resume position + carousel progress are identical to before.
- `ReadingProgress` is re-exported from `gashuu-core`; `OpenRegistration` too.
- As shipped in #60, the same invariant was enforced as a headless `debug_assert!` in core and
  respected via a `page_count > 0` guard at the UI call site. This two-layer runtime enforcement was
  later SUPERSEDED by #65, which lifted the invariant into the type system (`NonZeroUsize`) — see the
  Update section below. (The `tracing::warn!` on the `open_file == None` branch is a separate
  condition and remains.)
- A serde-shape test (`reading_progress_is_not_persisted`) locks that the value object never leaks
  into `library.json`.

## Update (#65): unknown total lifted from a 0 sentinel into the type system

The `0 = unknown` page count, originally a bare `usize` sentinel with a runtime guard, was lifted
into the type system:

- `ReadingProgress.total` is now `Option<usize>` (now `Option<NonZeroUsize>`)
  (`total() -> Option<usize>`); `fraction()` returns `0.0` for `None` and defensively for `Some(0)`
  (`Some(0)` is now unrepresentable; guard is `t <= 1`).
- `Book::page_count_opt() -> Option<usize>` is the public accessor (the old `page_count() -> usize`
  was removed). The STORAGE is unchanged — `Book.page_count` is still a `usize` with `0` on disk for
  an unknown/old file, `LIBRARY_VERSION` still 1 — and the accessor maps stored `0 → None`.
- `set_page_count(_, NonZeroUsize)` + `register_opened(_, Option<NonZeroUsize>)` make `0`
  unrepresentable at the write boundary, which DISSOLVED both the core `debug_assert` and the UI
  `page_count > 0` guard recorded in the implementation note above. The UI converts at the boundary
  with `NonZeroUsize::new(page_count)` (a zero-page open → `None` → back-fill skipped).

This stayed WITHIN alternative (B)'s deferral: `Option`/`NonZeroUsize` are confined to
`ReadingProgress` and `Book`; there is still NO project-wide `PageIndex` newtype across
`spread.rs` / `cache.rs` / `ViewerState`. The `open_file == None` `tracing::warn!` remains.

## Amendment 2026-07-25: position-normalized fraction — Alternative (C) ADOPTED

Alternative (C) above ("redefine the persisted fact so completion is representable") was recorded
as REJECTED for #60. It was subsequently ADOPTED (issue #454, 2026-07). The Decision 1 derivation
formulas stated above are therefore SUPERSEDED by the ones below; Decisions 2 and 3, and the
whole Update (#65) type-system lift, are unaffected.

### Shipped formulas (authoritative; verbatim from `crates/gashuu-core/src/reading_progress.rs`)

- Fields: `ReadingProgress { last_viewed: usize, total: Option<NonZeroUsize> }` — immutable,
  `Copy`, headless.
- `current() = last_viewed.saturating_add(1)` (1-based display page, always >= 1). Unchanged.
- `fraction()` — POSITION-NORMALIZED, spanning the last page INDEX so the final page reads
  exactly 1.0:

  ```rust
  match self.total {
      Some(t) if t.get() > 1 => (self.last_viewed as f32 / (t.get() - 1) as f32).clamp(0.0, 1.0),
      _ => 0.0,
  }
  ```

- `is_finished() = total.is_some_and(|t| t.get() > 1 && last_viewed >= t.get() - 1)`.
- `is_at_start() = (last_viewed == 0)` — a START-POSITION predicate, not "never read": a book left
  on its first page also satisfies it. It REPLACES the `is_unread()` named in Decision 1, which
  never shipped.
- Write-back rule (`crates/gashuu/src/viewer_state.rs`, `resume_index_to_persist()`): persist
  `total - 1` when the CURRENTLY DISPLAYED spread contains the final page index
  (`spread.leading == total-1 || spread.trailing == Some(total-1)`), otherwise the spread leading
  (`index()` when there is no source). So `last_viewed` stores the leading page of the last-viewed
  spread EXCEPT on the final-page spread, which stores the final page index. Both values normalize
  (`jump_to` -> `SpreadContext::normalize`) onto the SAME spread on reopen.

  **Amendment ([43/43]), 2026-11-24.** `SpreadNavigation::resume_index_to_persist()` in `crates/gashuu-core/src/spread.rs` owns the write-back rule. `ViewerState` delegates to it. Reopening restores the same spread only while the effective layout is unchanged. Auto depends on window aspect and inherited fields follow current global defaults, so the stored page selects the spread that contains it under the current layout.

### Accepted side effects

- A one-page book and an unknown total both yield `fraction() == 0.0` and
  `is_finished() == false`: a one-page book has no meaningful progress bar and is never "finished".
- A position is clamped into the book at construction (`last_viewed.min(total - 1)` when the total
  is known; verbatim when it is `None`). For a stale input past the final index, `fraction()` still
  clamps to `1.0` and `is_finished()` still reports true (behaviour unchanged).
  `Library::set_page_count` and `merge_group` also repair the persisted pair, so bad data is fixed
  once rather than re-clamped on every read.
- The persisted resume stays a BARE page index and `LIBRARY_VERSION` stays 1 — no migration.
  Resumes saved before the finished-aware write-back therefore reach 100% only after the reader
  revisits the final spread.
- `fraction() == 1 <=> is_finished()` holds for `total > 1` in exact arithmetic; in `f32` it can
  break beyond 2^24 pages (latent, unreachable for real books).
- The original Costs bullet "Persisted semantics remain mode-dependent ('leading-of-last-spread')
  — a known, documented deferral" is RESOLVED by the final-page exception above.

### Superseded statements in this record

| Section (original text kept intact) | Superseded claim | Current truth |
| --- | --- | --- |
| Decision 1 | `ReadingProgress { reached, total }` | fields are `{ last_viewed, total }` |
| Decision 1 | `fraction()` … `total == 0 -> 0.0` | Unknown totals yield `0.0` and one-page totals yield `1.0`. |
| Decision 1 | `is_unread()` | never shipped; `is_at_start()` is the shipped predicate (predicate deleted in b94f19b; see the predicates-removed rows below) |
| Alternatives (C) | "Rejected for THIS decision" | ADOPTED (issue #454); see this Amendment |
| Positive, bullet 1 | "the `total == 0` guard" | `fraction()` handles unknown and one-page totals explicitly. |
| Costs, bullet 2 | "permits `reached > total`" | The recorded index may exceed the final page index. `last_viewed()` bounds the resume page when the total is known. |
| Costs, bullet 3 | "Persisted semantics remain mode-dependent … deferral" | resolved (final-page exception) |
| Update (#65), bullet 1 | "`total` is now `Option<usize>`" | the field and `total()` both use `Option<NonZeroUsize>` |
| Update (#65), bullet 1 | "`fraction()` returns `0.0` … defensively for `Some(0)`" | `NonZeroUsize` makes `Some(0)` unrepresentable. |
| Amendment, Accepted side effects, bullet 1 | A one-page book has fraction `0.0` and is never finished. | A known one-page total yields fraction `1.0`. |
| Amendment, Accepted side effects, bullet 2 | Construction clamps a known-total position. | `last_viewed()` clamps the position on read. |
| Decision 2 | "It is TRANSIENT" | Each `Book` stores a `ReadingProgress` and serializes its two components through `BookRecord`. |
| Amendment, Accepted side effects, bullet 2 | "`Library::set_page_count` and `merge_group` also repair the persisted pair" | A count update keeps the recorded index. A merge keeps a single member's progress pair. |
| Amendment, Shipped formulas | `current() = last_viewed.saturating_add(1)` | `current()` uses the clamped read, `last_viewed().saturating_add(1)`. For example, `ReadingProgress::new(40, nz(5)).current() == 5`. See "Amendment: clamp on read". |
| Amendment, Shipped formulas | `fraction()` uses the raw `last_viewed` and returns `0.0` for a known one-page total. | Unknown totals yield `0.0`. Known one-page totals yield `1.0`. Other known totals use the clamped `last_viewed() / (total - 1)`. See "Amendment: clamp on read". |
| Amendment, note after this table | Architecture is "already consistent with the formulas above". | The architecture entry reflects "Amendment: clamp on read". |
| Update (#65), bullet 2 | `Book::page_count_opt()` is the public accessor | Callers use `book.progress().total()`. |
| Previous amendment, after this table | The book accessor remained unchanged. | Issue [2/45] removed the forwarding accessor. |
| Amendment: `Book` stores `ReadingProgress`, first paragraph | The constructor and setters clamp the stored index. | Construction stores the index verbatim. A count update keeps it. Recording the displayed resume page also keeps it. |
| Amendment: `Book` stores `ReadingProgress`, first paragraph | A merge combines the maximum stored index and the first known count. | A merge selects one member's pair using the clamp-on-read merge rule below. |
| Amendment: `Book` stores `ReadingProgress`, second paragraph | A stale index is corrected on load and saved at the new value. | Loading and saving preserve the recorded index. |
| Decision 1, the `is_unread()` row above, and shipped formulas | `is_at_start()` is a shipped predicate. | Deleted in b94f19b; use `last_viewed() == 0`. |
| Shipped formulas | `is_finished()` is a shipped predicate. | Deleted in b94f19b; use `fraction() == 1.0`. |
| Amendment, Accepted side effects, bullet 1 | `is_finished()` reports completion. | Read completion as `fraction() == 1.0`; see the [clamp-on-read amendment](#amendment-clamp-on-read-issue-1445) for the one-page rule. |
| Amendment, Accepted side effects, bullet 2 | `is_finished()` reports true. | Read as `fraction() == 1.0`. |
| Amendment, Accepted side effects, bullet 4 | `is_finished()` is equivalent to the fraction check. | The deleted predicate is replaced by `fraction() == 1.0`. |

`Book::page_count_opt() -> Option<usize>` (Update #65, bullet 2) is UNCHANGED and still correct
(`crates/gashuu-core/src/library.rs:120`).

See [architecture.md](../architecture.md), "reading_progress", for the as-built module entry
(already consistent with the formulas above).

## Amendment: `Book` stores `ReadingProgress`

Each `Book` holds its resume index and measured total in one `ReadingProgress`.
`ReadingProgress::new` owns the resume clamp. Both setters delegate to it through
`with_last_viewed` or `with_total`. With a known count, `set_resume_page` now stores at most
the final index and reports a change only if the resulting position differs. With an unknown
count, it keeps the requested index until a measurement supplies a bound. A merge constructs
progress from the maximum stored index and the first known count in member order.

The private `BookRecord` keeps the version 1 JSON field order and encoding. It writes
`last_page` and `page_count` as integers, with zero for an unknown count, and omits empty
overrides. `ReadingProgress` is never serialized as its own shape. `LIBRARY_VERSION` stays 1.
Loading a stale record clamps the resume index in memory. The file receives the corrected
index on the next ordinary save.

## Accessors (issue [2/45])

`ReadingProgress::total()` returns `Option<NonZeroUsize>` and is the only page-count
accessor. Issue #833 removed `Book::page_count_opt()` and `ReadingProgress::total_count()`
and made the `with_total` and `with_last_viewed` builders crate-private.

## Amendment: clamp on read (issue [14/45])

Only reader navigation moves the bookmark. A page-count measurement updates the total
and preserves the recorded page. `last_viewed()` clamps the index to `total - 1`
when the total is known. `current()` and `fraction()` derive their values from that
resume index. Writing back the displayed resume page preserves the recorded page,
so a temporarily shorter archive can reopen at the original bookmark once its full
page count returns.

Version 1 JSON stores the recorded index verbatim. `last_page` can exceed
`page_count - 1` for a known count. Older builds can read such records and clamp
the pair on load.

A duplicate merge keeps one member's progress pair. Among members with a known
total, it takes the highest clamped resume index, choosing the first member in
iteration order on ties. If all totals are unknown, it keeps the highest recorded
index with an unknown total.

A known one-page total yields `fraction() == 1.0`. The add flow and cover-count
prefetch can measure totals before a book is opened, so an added one-page book can
show as complete before its first open. An unknown total yields `0.0`.

## Amendment 2026-12-06: predicates removed

The superseded rows above correct the predicate formulas and their references in Decision 1 and the accepted side effects. Both predicates were deleted in b94f19b because no production code called them.

**Amendment ([27/45]).** `ReadingProgress::total()` returns `Option<PageCount>`, with `None` for an unknown total.
