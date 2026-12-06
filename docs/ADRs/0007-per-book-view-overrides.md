# ADR-0007: Per-book view overrides with a global fallback

- Status: Accepted
- Decided: 2026-06-03
- Related: [ADR-0005](0005-settings-persistence.md) (versioned JSON persistence / `Settings`),
  [ADR-0006](0006-reading-position-value-object.md) (the per-book reading-position value object),
  [ADR-0002](0002-layered-two-crate-architecture.md) (core↔UI boundary)

## Context

The four view preferences — `reading_direction`, `spread_mode`, `cover_mode`, `fit_mode` — were
GLOBAL: a single value in `Settings` applied to every book. But these preferences are naturally
per-book (a manga reads RTL while a Western comic reads LTR; a wide art book wants double spreads
while a phone-format webtoon wants single). Readers expect a book to reopen in the layout they left
it in, without re-toggling. The change must (a) keep a sensible global DEFAULT for never-touched
books, (b) keep `library.json` byte-compatible with files written before the feature, and (c) not
let one book's preference silently overwrite the global default.

## Decision

Model the four preferences as a PER-BOOK override that falls back to the global `Settings`.

1. **Uniform 4-field override — no book-intrinsic vs. environment split.** All four modes are
   treated identically as overridable, even though one could argue `reading_direction` is
   book-INTRINSIC (a property of the work) while `spread_mode`/`fit_mode` are ENVIRONMENT (a
   property of the screen/window). That split is DELIBERATELY DEFERRED, not rejected: the
   per-field `Option<Enum>` shape preserves room to later make a subset inherit-only or
   environment-scoped without reshaping storage.
2. **A persisted PARTIAL + a transient TOTAL.** `ViewOverride` (persisted on `Book`) is partial —
   one `Option<Enum>` per field, `None` = inherit the global default (an ACTIVE choice, not
   "unknown"). `ResolvedView` (transient, never persisted) is total — every field concrete,
   produced ONLY by `ViewOverride::resolve(&Settings)`, the single definition of the per-field
   `unwrap_or(global)` merge. This makes "an unresolved view reaches the renderer" unrepresentable.
   See [patterns.md](../patterns.md), "Partial/total override pair".

   **Amendment ([43/43]), 2026-11-24.** `ViewOverride::resolve(&self, global: ResolvedView)` takes the global modes supplied by `Settings::view_defaults()`.
3. **Persist on `Book`, backward-compatible.** `Book.overrides: ViewOverride` is
   `#[serde(default, skip_serializing_if = "ViewOverride::is_empty")]`, with per-field
   `skip_serializing_if = "Option::is_none"`, so an all-`None` override emits NO key and an old
   `library.json` round-trips byte-identically. `LIBRARY_VERSION` is unchanged (same mechanism as
   `Book::page_count` / `Settings`' forward-compat fields).
4. **Scope by screen.** ONE `SettingsDialog` edits different targets by `ui.get_screen()`: the
   Library screen edits the GLOBAL `Settings` defaults; the Viewer screen edits the current book's
   override. The Viewer dialog also exposes a "Reset to global" button
   (→ `ViewOverride::none()`).

   > Note: the library-screen dialog's seeding/restore gained a runtime SNAPSHOT (including the
   > pending "inherit global" flag) — see the Amendment at the end of this record.
5. **Two named writes, one per scope.** `LeavePointService::persist(route)` in `view_sync.rs`
   routes each leave point to the appropriate sink. `RuntimeView::store_as_global` writes the
   runtime modes to global `Settings` on Library dialog close and on exit or dialog-free suspend
   with no book open. `DialogSession::end` also uses it to commit a Library-scope edit before
   restoring the book's view. The private `stage_view_override_write_back` stages the open book's
   override on per-book leave routes. The aggregate owns the override mutation
   (`Library::set_overrides` / `overrides_for`); there is no `Book` setter.

## Alternatives considered

- **(A) Keep view modes global only.** Rejected: a reader with both manga and Western comics must
  re-toggle direction on every switch; nothing is remembered per book.
- **(B) Split book-intrinsic (direction) from environment (spread/fit) and scope each differently.**
  Deferred, not rejected — see Decision 1. Building it now would add UI/semantic complexity before
  there is evidence the split matters; the `Option<Enum>`-per-field shape keeps the door open.
- **(C) Persist only the fields the user explicitly CHANGED (change-tracking), so a book keeps
  inheriting global for untouched modes.** Rejected for the first cut: the leave-point write-back
  snapshots the whole runtime tuple, which pins all four fields to `Some` after the first leave. A
  precise diff against the resolved baseline at every toggle is more state and more failure modes;
  the "Reset to global" button covers the escape hatch. The partial shape still allows
  change-tracking later with no storage change. (Trade-off recorded in
  [patterns.md](../patterns.md), "write-back-at-leave-point".) (The value-diff form of this
  alternative is now ADOPTED; see the 2026-08-16 amendment. Explicit touched-field tracking remains
  rejected.)
- **(D) Bump `LIBRARY_VERSION` + migrate for the new field.** Unnecessary: a defaulted, empty-skipped
  nested field is forward/backward-compatible (ADR-0005's `#[serde(default)]` mechanism).

## Consequences

### Positive

- A book reopens in the layout it was left in; never-touched books follow the global default.
- Old `library.json` files load unchanged; untouched books stay byte-identical on the next save (the
  empty override emits no key).
- The merge rule lives in exactly one place (`resolve`), unit-tested with per-field ISOLATION tests
  (each field resolves to its OWN global field) that guard a field-swap copy/paste bug.
- The core stays headless: `ViewOverride`/`ResolvedView` carry no `slint`/`tracing`; the UI consumes
  `ResolvedView` via `RuntimeView::apply`.

### Costs / trade-offs accepted

- After the first leave from a book, its override pins ALL FOUR fields to `Some` (full override) — it
  stops tracking later global changes for those modes until reset. The Viewer dialog's "Reset to
  global defaults" clears it back to all-`None`. (Now superseded by the 2026-08-16 leave-point
  diff-write amendment.)
- The book-intrinsic vs. environment distinction is unmodeled (Decision 1 / Alternative B); a window
  resize on one machine writes back a `spread_mode` that travels with the book.

## Implementation notes (as-built deltas)

- **A shipped-then-caught clobber bug.** When a global-only setting becomes per-context, EVERY
  runtime→global write (formerly `reconcile_settings`, now `RuntimeView::store_as_global`) becomes a
  potential clobber. The plan gated the EXIT reconcile on "no book open" but MISSED a second
  reconcile on the open path (inside
  `OpenBookUseCase::run`, behind the `track_recent_files` save gate): runtime modes are NOT reset on
  open (the new book's `ResolvedView` is applied later), so that save wrote the OUTGOING book's
  per-book modes into the global defaults. Fixed by NOT reconciling on the open-time save. Recorded
  as the headline harness in [patterns.md](../patterns.md), "Write-direction invariant audit".
- The invariant, stated explicitly: GLOBAL view modes are written only by a Library-scope dialog
  lifecycle (close or session end) and the no-book-open exit path; PER-BOOK overrides ONLY at leave
  points (`write_back_view_override` (now `stage_view_override_write_back`)).
- **Wave-1 DDD refactor: one routing chokepoint.** The per-book write remains private to
  `view_sync.rs`; the global helper is `pub(crate)` so `DialogSession::end` shares the exact same
  reconcile operation as the routing chokepoint, `persist_view_modes` (now `LeavePointService::persist`)
  `(route: ViewModeRoute, …)`. `ViewModeRoute` names the leave point
  (`DialogClosedOnLibrary` / `DialogClosedOnViewer` / `LeaveViewer` / `OpenDifferentBook` /
  `AppExit`) and ONE `match` routes each to its sink: `DialogClosedOnLibrary` → global reconcile;
  the three per-book points → `write_back_view_override` (now `stage_view_override_write_back`);
  `AppExit` → per-book write-back, then global reconcile ONLY when no book is open. The clobber-trap
  rationale (the shipped-then-caught bug above) now lives as a comment on the chokepoint, and the
  write-direction audit (`patterns.md`) reduces to auditing this single match rather than
  enumerating route call sites. The one intentional non-route caller is the recorded-scope session
  boundary described below. (`OpenDifferentBook` is invoked from `OpenBookUseCase::run` in `app.rs`;
  all other routes from `main.rs`.)
- **The leave-point snapshot writes all four fields `Some`, in tension with `None` = inherit
  (Decision 2 / Costs).** `write_back_view_override` (now `stage_view_override_write_back`)
  snapshots the WHOLE runtime tuple, so after the first leave a book's override pins all four modes
  to `Some(_)` even for modes the user never touched — the book never returns to "inherit global"
  without an explicit "Reset to global". Resolution: per-book overrides are an OPENED-BOOK SNAPSHOT
  that intentionally does NOT track later global changes; this is accepted, not a bug. The
  diff-write alternative (persist only fields that DIFFER from global at write time, keeping
  untouched modes `None`) was considered and DEFERRED — it is more state and more failure modes,
  and the `Option<Enum>`-per-field shape keeps the door open (Alternative C). (Now superseded by
  the 2026-08-16 leave-point diff-write amendment.)
- No new dependencies; `LIBRARY_VERSION` unchanged.

## Amendment 2026-07-25: the library-screen dialog session snapshots the open book's runtime AND its pending-inherit flag

- **`DialogSession` (`crates/gashuu/src/dialog_session.rs`) is the seam Decision 4 did not name.**
  `open(scope, ...)` records `DialogScope::Library` or `Viewer`. Library scope captures
  `RuntimeSnapshot { view: ResolvedView, inherit_pending: bool }` for the open book (`None` when no
  book is open) and THEN seeds the runtime with `RuntimeView::apply_global`. Viewer scope
  leaves the runtime untouched.
  Persistence routes by this recorded scope, not the screen at close; focus restoration still uses
  the current screen.
- **Idempotent `end()` closes every session boundary.** It commits the Library edit via
  `RuntimeView::store_as_global`, restores the book's view via `RuntimeView::apply`, and then
  restores the pending reset intent before clearing the scope and snapshot. It is called from
  both `on_close_settings` branches, from `run_exit_persistence` before `AppExit` persistence,
  and from `on_open_finalize` before `apply_probed` (four call sites total).
- **The restore order is load-bearing.** The original setters cleared the pending flag on mode
  changes, so the session had to restore it after applying the view. Under the sub-amendment
  below, the pending intent records the restored view when applicable. "Reset to global"
  (`reset_to_global`) uses `RuntimeView::apply_global` before recording the installed view.
- **The defect this closes.** A global edit made from the Library dialog mutated the SHARED runtime
  and cleared the OPEN BOOK's `inherit_pending`; the next leave point then wrote a FULL override
  pinning the OLD global values onto that book — the reset silently undone AND frozen stale. On the
  Library screen the runtime is only a global-seeded scratchpad, so clearing the BOOK's pending
  state from a GLOBAL edit is a category error.
- Only the per-book dialog can request a reset. The Library dialog preserves the book's reset
  intent across edits to the shared runtime.
- **Explicitly rejected:** screen-gating the individual combo handlers so they skip the flag clear
  on the library screen. It scatters the invariant across four handlers and misses every future
  setter; the session owns it in one place instead.
- Decision 4's screen-scoped routing and Decision 5's two named writes are otherwise unchanged. See
  [architecture.md](../architecture.md), "dialog_session", and [patterns.md](../patterns.md),
  "Per-book view overrides".

### Sub-amendment 2026-08-16: pending inherit is session-owned and derived

- This sub-amendment supersedes the flag ownership and setter-clearing mechanics above; the
  recorded-scope lifecycle and apply-then-restore ordering remain in force.
- The pending-inherit intent now lives on `DialogSession` as
  `pending_inherit: Option<ResolvedView>`; `ViewerState` no longer carries a flag or asks every
  view setter to clear one. `reset_to_global(&mut self, ...)` applies the globals first and then
  records the installed runtime view.
- `inherit_pending(current)` derives the write-back guard from
  `pending_inherit == Some(current)`. Any viewer or viewport mode change therefore disables the
  guard by making the live runtime differ, including future setters and fit-mode changes, without
  handler-specific clearing.
- A Library-scope snapshot captures the pending target at open. The divergence sub-amendment
  below specifies how `end()` restores it after reconciling the global defaults. Replacing or closing
  the open book explicitly discards the intent in `OpenBookUseCase::apply_probed` and
  `RemoveBooksUseCase::run`.
- One behavior changes deliberately: if the user changes modes after reset and later returns the
  runtime to exactly the reset-installed view, the equality predicate re-arms the pending intent.
  `reset_then_change_and_change_back_is_pending_again` pins this behavior.

### Sub-amendment 2026-08-16: ending a Library session commits its global edit

- `DialogSession::end(state, viewport, settings)` commits the live runtime into `Settings` when,
  and only when, the recorded scope is `Library`. Viewer-scope end and no-session end remain pure
  no-ops for `Settings`. The commit is in-memory only; the existing Library-close and app-exit save
  points remain unchanged, while an async-open end receives the same durability as other in-memory
  settings edits.
- The order is load-bearing: (1) reconcile the LIVE runtime into `Settings`; (2) restore the open
  book's snapshot and its pending-inherit intent; (3) clear scope and snapshot. Restoring before
  reconciling would write the OPEN BOOK's view into the global defaults, recreating the ADR-0007
  clobber this boundary prevents.
- The `DialogClosedOnLibrary` route remains intact and still runs before `end` in the close branch.
  It and `end` therefore write the same unchanged runtime value twice; the operation is
  idempotent, and the routing table remains unchanged.
- This closes the hole where an async open or app exit ended a Library session, cleared its scope,
  and silently discarded the global edit before the eventual close or exit save. The async-open
  path still restores before `apply_probed`, and the exit path still restores before `AppExit`
  write-back, so neither can pin the global scratchpad onto the open book.

### Sub-amendment 2026-11-23: the Library-session snapshot keeps divergence, not resolved values

Before seeding the Library dialog, capture `ViewOverride::differences_from(view, global)` for
the open book. On end, reconcile the dialog's runtime into Settings first, then resolve the
captured divergence against those updated defaults. Diverging fields keep the book's value and
inheriting fields follow the new defaults. With no edit, resolving restores the original view.

Keep the original resolved view for the pending-reset comparison. If the saved pending target
matched that view, move it to the restored view so the reset stays armed. Otherwise retain the
saved pending target, including its absence.

As with leave-point write-back, an explicitly selected value equal to the global default counts
as inherited. It follows a later edit to that default because the value diff carries no record
of which controls the user touched.

## Amendment 2026-08-16: the leave-point write-back is a diff against global

- The deferred diff-write outcome in Alternative C is now ADOPTED. At each leave point, every
  runtime field is compared with the matching global `Settings` value in force at write time:
  unequal values persist as `Some(runtime)`, while equal values persist as `None` (inherit).
  `ViewOverride::differences_from(view, global)` is the inverse beside `resolve`, with the invariant
  `differences_from(view, global).resolve(global) == view`. This is a value diff, not touched-field
  or dirty-flag tracking; explicit change tracking remains rejected.
- The deliberate user-visible consequence is that a book sitting at the current global value now
  FOLLOWS a later change to that global. Write-back is therefore not idempotent with respect to a
  changing global, which is the active-inheritance meaning of `None` from Decision 2.
- `ViewOverride::none()`, `is_empty()`, and the serde skip shape are unchanged.
  `LIBRARY_VERSION` remains 1, and `library.json` remains byte-compatible: an all-inheriting book
  still emits no `overrides` key.
- Existing full four-field overrides require no migration and receive no load-time rewrite. They
  narrow naturally to the fields that differ from global on their next leave point.

### Sub-amendment 2026-12-06: opening and closing the Library dialog may move the bookmark (FC-03)

When an open book's spread or cover mode differs from the global mode, entering the Library, opening Settings, and closing it without changes re-normalizes the runtime position under the global layout and then the book's layout. The runtime leading page can move back by up to two pages. The saved bookmark also follows the final-page rule: when the spread contains the last page, the last page is saved. Consequently, the bookmark can move back further. For example, in a six-page book in double-page mode with a paired cover for the book and a standalone cover globally, the Library leave saves page 6 on the last spread (pages 5–6). Opening Settings moves the leading page from 5 to 4; closing Settings restores the paired layout and moves it to 3. Dialog close itself does not write the position back; a later position-writing leave point, such as exiting, saves page 3, three pages back.

This is accepted and is not a target of any issue. The view-mode anchor rule (#844) may change it incidentally; if it does, a later docs edit updates this note.
