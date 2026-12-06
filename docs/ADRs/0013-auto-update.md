# ADR-0013: In-app auto-update via GitHub Releases, hybrid packaging-aware action

- Status: Accepted
- Decided: 2026-07-01
- Related: [ADR-0002](0002-layered-two-crate-architecture.md) (the core↔UI boundary — this feature's
  pure decision logic lives in `gashuu-core`, all I/O in `gashuu`), [ADR-0005](0005-settings-persistence.md)
  (the versioned-JSON `Settings` this feature adds three backward-compatible fields to)
- Spec / brainstorm: `.claude/plans/auto_update_design.md`, `.claude/plans/auto_update_plan.md`

## Context

gashuu ships unsigned, portable artifacts with no update mechanism — a user on an old version has
no in-app signal that a newer release exists, and no path to it besides remembering to check GitHub.
The distribution forms differ enough per platform that a single update mechanism cannot treat them
uniformly:

- **macOS**: a `.app` bundle, ad-hoc self-signed (`codesign --sign -`, see the macOS ad-hoc signing
  harness in memory), **not notarized**. A downloaded, swapped `.app` picks up the
  `com.apple.quarantine` extended attribute, and a freshly-swapped ad-hoc-signed bundle frequently
  fails Gatekeeper's re-check on relaunch ("gashuu is damaged and can't be opened") — in-place
  self-replace is unsafe here.
- **Windows**: a single portable `gashuu.exe`, no installer, unsigned. In-place self-replace is
  feasible via the standard "rename the running exe, write the new one, relaunch" trick.
- **Linux**: two artifacts. A `.deb` installs to `/usr/bin` and is apt/dpkg-managed — replacing it
  in-place needs root and fighting the package manager is unsafe. An `.AppImage` is a single
  portable file at a path exposed via `$APPIMAGE` — safe to self-replace.

A single "always self-replace" strategy is therefore unsafe on macOS and on the deb form; a single
"never self-replace, always open the browser" strategy leaves the two genuinely safe forms
(AppImage, Windows portable) with an unnecessarily manual update. Full silent auto-update (download
+ install with no consent, on every platform) is rejected outright: on the safe forms it removes the
user's ability to defer an update mid-session, and on macOS/deb it cannot be made safe without
notarization (Apple) and Authenticode (Microsoft) — both a signing-certificate cost and a build/CI
change that is out of scope for this decision.

The layered architecture (ADR-0002) is a hard constraint: `gashuu-core` stays headless (no `slint`,
no `tracing`, and — per this feature's added rule — no networking either). Everything this feature
needs to *decide* (is a version newer, which packaging form is this, which asset matches it, does a
downloaded byte string match its checksum) is pure and can be unit-tested without a network or a
filesystem; everything it needs to *do* (HTTP fetch, download, replace the running binary, open a
browser, reveal a file in Finder/Explorer) is I/O and belongs in the `gashuu` UI crate.

## Decision

An in-app updater that checks GitHub Releases on startup (throttled to once per 24h) and on demand,
notifies the user via a modal, and — on confirmation — takes a **hybrid, packaging-aware update
action**: self-replace on the two safe forms, a reliable guided/manual path everywhere else.

1. **Check timing.** On startup, `handlers::start_update_check` is called directly, right before
   `ui.run()`; its UI mutations only take effect once the Slint event loop is running, because they
   are queued via `slint::invoke_from_event_loop` (the background fetch dispatches its callback
   through that queue rather than touching the UI synchronously) — no `Timer::single_shot` idiom is
   involved here (that idiom is used elsewhere, e.g. window-geometry-persistence, per memory).
   gashuu-core's `should_check(last_check, now, CHECK_INTERVAL_SECS)` gates an
   automatic check to once per 24h (`CHECK_INTERVAL_SECS = 24 * 60 * 60`), and only if
   `Settings.auto_update_check` is enabled. A manual "Check for updates now" button in the Settings
   dialog's About section bypasses both the toggle and the throttle (`force = true`).
2. **Detection is pure core logic.** `gashuu_core::update::version::is_update_available(current,
   latest)` parses both strings as semver (tolerating a leading `v`/`V`), returns
   `latest > current`; `should_notify` additionally suppresses a version the user chose to skip
   (`Settings.skipped_version`). `release::parse_latest_release` parses the GitHub
   `releases/latest` JSON payload into a `ReleaseInfo { tag, version, html_url, body, assets }`.
   `releases/latest` (used, not `releases`) automatically excludes prereleases and drafts.
3. **Notification is a modal, not a passive badge.** `UpdateAvailableDialog.slint` (`GlassModal`-based,
   mirroring `ConfirmDialog`'s modal-key-trap idiom but extended to three stops) presents
   `Current vX → Latest vY`, a release-notes link, and three actions: **Update now**, **Later**
   (the default-focused, safe choice — also bound to Esc and Return so a reflexive keypress can
   never fire an update) (amended: while an install is in flight Later/Skip/Esc/Return/backdrop are
   BLOCKED and do NOT dismiss — see the Amendment), and **Skip this version** (persists
   `skipped_version` so that release is never re-notified).
4. **Packaging detection drives the post-confirmation action — the hybrid core.**
   `gashuu_core::update::packaging::detect_packaging(exe_path, appimage_env)` classifies the running
   build from `std::env::current_exe()` and `$APPIMAGE` alone (no `cfg!(target_os)`, so every branch
   is unit-testable on any host): `$APPIMAGE` set → `LinuxAppImage`; exe path contains
   `.app/Contents/MacOS/` → `MacOsApp`; exe path ends in `.exe` → `WindowsPortable`; exe path starts
   with `/usr/` → `LinuxDeb`; anything else (e.g. `cargo run`'s `target/debug/gashuu`) → `Unknown`.
   `Packaging::strategy()` maps each form to an `UpdateStrategy`:
   - `SelfReplace` (Linux AppImage, Windows portable) — download the platform asset, verify it, and
     replace the running binary in place, then relaunch.
   - `RevealDownload` (now `ManualInstall`) (macOS `.app`) — download + verify, then reveal the saved file in Finder for a
     manual drag-into-`/Applications` install (in-place replace is unsafe here per the Context).
   - `OpenReleasePage` (now `ExternalInstall`) (Linux deb, Unknown) — just open the GitHub release page in the browser; deb
     defers to apt/dpkg (never fights the package manager), and an unknown/dev build has no
     sensible self-update target.
   The **consent dialog is shown for every form** — "Update now" always requires an explicit click
   (or Tab→Space); only the action *behind* that click differs by packaging.
5. **Every download is verified before use.** The release's `SHA256SUMS` asset is parsed
   (`verify::parse_sha256sums`, accepting both the coreutils `"<hex>  <name>"` and binary-marker
   `"<hex> *<name>"` formats) and the downloaded asset's SHA-256 (`verify::sha256_hex`, `sha2` crate)
   is compared against it (`verify::verify`) before the bytes are written to disk or a replace is
   attempted. A checksum mismatch aborts with an error and falls back to opening the release page —
   never a half-verified install.
6. **Unauthenticated GitHub API.** The `releases/latest` endpoint is called without a token; GitHub's
   unauthenticated rate limit (60 requests/hour/IP) is comfortably inside the 24h automatic-check
   throttle, and a manual "Check now" click is a human-paced action, not a loop.
7. **Two shipping stages, same design.** PR1 ships the full detection/notify/consent flow and the
   guided paths (`RevealDownload` (now `ManualInstall`), `OpenReleasePage` (now `ExternalInstall`)) for every packaging form, including
   `SelfReplace` forms — which, until PR2 lands, fall back to `OpenReleasePage` (now `ExternalInstall`) rather than
   replacing anything. PR2 replaces that fallback arm with the real self-replace pipeline
   (download → extract → verify → atomic replace → relaunch) for Linux AppImage and Windows
   portable. Splitting this way keeps each PR under the ~1000 production LOC guideline and lets the
   lower-risk notify/guided-download path ship and be used before the higher-risk in-place binary
   replacement is added.

## Alternatives considered

- **Full silent auto-update on every platform (rejected).** Update-and-relaunch with no consent
  step. Rejected because it is unsafe under the current unsigned packaging: on macOS a swapped,
  ad-hoc-signed `.app` risks the quarantine/Gatekeeper "damaged" failure with no user step to
  recover from, and on Linux deb an unattended replace would need root and would fight dpkg's
  ownership of `/usr/bin`. Making it safe would require macOS notarization and Windows Authenticode
  signing — a real cost (paid certificates, CI changes) that is out of scope for this decision.
- **Uniform guided-download-only (rejected).** Always just open the release page, never self-replace.
  Simple and safe everywhere, but needlessly manual on the two forms (AppImage, Windows portable)
  where an in-place replace genuinely is safe — rejected in favor of the hybrid so the safe forms get
  a one-click update.
- **The `self_update` crate (rejected).** Targets a single loose binary; has no concept of a `.app`
  bundle or a `.deb`-managed install, so it does not fit the hybrid, packaging-aware strategy without
  being fought at every branch. A minimal hand-rolled flow plus the `self_replace` crate (PR2, for
  the atomic-replace primitive only) gives full control over the per-platform branching this decision
  needs.

## Consequences

### Positive

- Users are notified of new releases without leaving the app, on all three platforms, on a schedule
  that respects GitHub's rate limit and the user's control (toggle + skip-version).
- The two packaging forms that can safely self-update (AppImage, Windows portable) get a one-click
  in-place replace + relaunch; the two that cannot (macOS `.app`, deb) get a safe, reliable fallback
  instead of a broken or fought-with-the-OS auto-replace.
- Every decision (newer-version, which packaging, which asset, checksum match) is pure and
  nextest-covered; only the side-effecting glue (HTTP, download, replace, open/reveal) needs manual
  per-OS verification, which keeps the CI-provable surface as large as possible.
- `gashuu-core` stays headless: no networking, no TLS, no filesystem access was added to it — only
  `semver` (comparison) and `sha2` (hashing), both pure and light.

### Costs / trade-offs accepted

- **First networking/TLS dependency in the workspace.** `ureq` (with its default rustls backend, no
  OpenSSL) is the first HTTP client gashuu has ever depended on, and lives entirely in the `gashuu`
  UI crate. `opener` (open URLs / reveal files) is also new. The self-replace step adds the
  `self-replace` crate (atomic in-place binary replacement, imported as `self_replace`); `zip` was
  already a workspace dependency (CBZ/ZIP archive support, ADR-0004) and is reused to extract the
  downloaded Windows release zip rather than adding a second zip crate.
- **Self-replace is per-form and not CI-verifiable.** `UpdateStrategy::SelfReplace` is wired
  end-to-end (`on_update_accept` → `self_replace_update` → `prepare_self_replace` →
  `apply_self_replace` / `relaunch_and_exit`), but the two forms replace differently and neither can
  run on the CI/macOS-dev host: Windows uses the `self-replace` crate to swap `gashuu.exe`; AppImage
  replaces the `$APPIMAGE` file (the running exe is a read-only mounted squashfs) via a staged
  sibling `<name>.new` + `chmod +x` + atomic rename. Both are covered by unit tests (zip extraction)
  plus the gates and hands-on per-OS runs; on any failure the handler falls back to opening the
  release page, so a broken self-replace degrades to the guided path rather than stranding the user.
  The hands-on procedure this bullet refers to is written down in
  [toolchain.md](../toolchain.md), "Post-release hands-on checklist: self-update + relaunch".
  See `docs/patterns.md`.
- **Unauthenticated GitHub API is a soft dependency on the 24h throttle holding.** If the throttle
  were ever bypassed or removed, unauthenticated calls could hit the 60 req/h/IP limit under heavy
  manual "Check now" use; accepted because the throttle is enforced in the same pure function
  (`should_check`) that gates the only automatic caller.
- **No delta updates, no update channels (beta/stable), no rollback.** Every update is a full-asset
  download of the latest full release; explicitly out of scope (YAGNI) alongside code
  signing/notarization.

## Implementation notes (as-built deltas)

- **Module layout matches the design 1:1.** `gashuu-core/src/update/{version,release,packaging,asset,
  check,verify}.rs` hold the pure decision logic; `gashuu/src/update/{mod,net}.rs` (now `{mod,net,install}.rs`) hold
  `fetch_latest_release_json` / `download_bytes` (blocking `ureq`, always called from a `rayon::spawn`
  thread, never the UI thread); `gashuu/src/handlers/update.rs` owns the Slint callback wiring
  (startup check, dialog actions, Settings About-section callbacks).
- **`Settings` gained three `#[serde(default)]` fields** (ADR-0005's versioned-JSON persistence,
  unchanged `SETTINGS_VERSION` — fully backward-compatible): `auto_update_check: bool` (default
  `true`), `skipped_version: Option<String>`, and `last_update_check: Option<i64>` (UNIX seconds).
- **The `!Send` boundary is bridged by a UI-thread-only stash, not by threading `Settings` into
  background closures.** `Rc<RefCell<Settings>>` is `!Send` and cannot cross into a `rayon::spawn`
  or `slint::invoke_from_event_loop` closure; the fetched `ReleaseInfo` is kept in a
  `thread_local!` `LATEST` cell on the UI thread, and the check timestamp is recorded on the UI
  thread *before* spawning the background fetch, so no background closure ever needs to capture the
  settings cell.
- **A Slint gotcha specific to this dialog is recorded in `docs/patterns.md`**: `UpdateAvailableDialog`
  declares a public `accept()` callback, which makes the bare `accept`/`reject` identifiers inside its
  `FocusScope.key-pressed` handler ambiguous with the `EventResult` enum variants of the same name;
  the fully qualified `EventResult.accept` / `EventResult.reject` is required there (see the patterns.md
  entry for the full explanation and the "Callback must be called" compiler error it otherwise
  produces).

## Amendment 2026-07-25: in-progress BLOCK semantics, stack-aware focus return, persist-before-relaunch, bounded network calls

### (i) In-progress BLOCK (extends Decision 3)

`is_action_allowed(action, in_progress)` in `gashuu-core/src/update/dialog.rs` is the authoritative
gate; the handler asks it before every arm. While a download/verify/install is in flight the dialog
is COMMITTED: "Update now" is disabled (a real disabled affordance, not a silently swallowed press),
and Later / Skip / Esc / Return / backdrop click do NOT dismiss — the dialog stays mounted, keeps
keyboard focus, and keeps showing progress. "Release notes" stays live (it neither dismisses nor
touches the pipeline). Why: a second accept started a SECOND download and, on `SelfReplace`, two
binary replacements racing the same staging path; and a dismissal cancelled nothing, so a user who
declined got a forced mid-session restart seconds later. **There is deliberately no cancellation** —
dismissal is BLOCKED, not aborted (recorded as deferred in `docs/scope.md`).

### (ii) Persist before relaunch (extends Decision 4's `SelfReplace` arm)

The relaunch runs the SAME shutdown sequence as a normal quit — page-count flush,
the `AppExit` leave point (the reading position AND the open book's per-book view override),
window-geometry capture, one settings save — and it runs it BEFORE spawning the replacement
process. `install::persist_then_spawn(persist, spawn)` makes that order explicit and unit-testable
without exiting the test process. The order is load-bearing: the new instance reads `settings.json`
/ `library.json` at startup, so anything written after the spawn can be read stale and then
clobbered. `exit(0)` stays, including the deliberate "exit even if the spawn failed" behavior.
Previously `exit(0)` bypassed the whole tail, so every successful self-update silently discarded
that session's position, overrides, geometry and resolved page counts.

### (iii) Stack-aware focus return

The update dialog is the TOPMOST modal, so it can be dismissed while `SettingsDialog`,
`SettingsDialog + ShortcutsOverlay`, or the delete `ConfirmDialog` are still open. Every dismissal
arm — Later, Skip, `ExternalInstall` accept, and the `ManualInstall` (macOS reveal) success arm,
which previously restored nothing at all — returns focus to the topmost SURVIVING surface via
`focus_target_after_dialog(stack, screen)` (ConfirmDialog > ShortcutsOverlay > SettingsDialog >
screen surface). **Never a screen surface while any modal is open**: the screen `FocusScope`s reject
every key under `any-modal-open`, so a screen restore under an open modal is a keyboard deadlock.
`if`-gated modals are refocused by bumping a focus epoch, never by id. The FAILURE arm keeps the
dialog OPEN and therefore restores nothing.

### (iv) Bounded network calls

Both HTTP calls go through configured `ureq::Agent`s. ureq v3 ships **no default timeouts at all**,
so an unconfigured call waits forever on a half-open socket, wedges the dialog in its in-progress
state, and permanently consumes one worker of the rayon pool shared with cover/thumbnail decode. The
check gets an end-to-end (global) budget; the download gets per-phase budgets (resolve, connect,
response headers, body) and deliberately NO global one, because a large asset on a slow link is
legitimate. ureq 3.3.0 has no per-read/idle/stall timeout; the property bought is "always fails in
bounded time", which routes to the existing release-page fallback. No new error variant, no new
user-facing string.

### (v) Strategy names

For the record: the shipped `UpdateStrategy` variants are `SelfReplace`, `ManualInstall` and
`ExternalInstall`. Decision 4's `RevealDownload` (now `ManualInstall`) / `OpenReleasePage` (now `ExternalInstall`) never shipped under those
spellings. See [architecture.md](../architecture.md), "update (pure decision logic)" and
"update (gashuu)".

## Amendment 2026-12-06: a future last-check stamp is due

An automatic check is due when there is no last-check stamp, the stamp is in the future,
or at least the minimum interval has elapsed since it. A stamp equal to the current time
is not due. In the FD-12 counterexample, `now = 1_796_468_000` (2026-12-05) and
`last = 70_370_692_959_752` previously suppressed automatic checks for more than five years;
the future stamp now makes the check due.

The caller stamps the current time before fetching, so the next launch sees a stamp at or
before its clock unless the clock moves backwards again. Even then, at most one check runs
per launch, so this does not create a nag loop or put GitHub's 60 requests/hour rate limit
at risk. Decision 1's throttle of once per 24 hours still holds for any monotonic clock.

## Amendment 2026-12-06: single-flight check; results are inert while an update runs

- (a) At most one release check runs at a time. Only the download pipeline writes
  `update-in-progress`. While a download, verification or install is running, a check
  result preserves the dialog and the stashed release. This closes FD-03 (a second
  download) and FD-04 (dismissal during a download).
- (b) A Settings request that joins a startup check upgrades it to manual. The shared
  result ignores `skipped_version` and updates the Settings status just as a standalone
  manual check would. During an update, it only clears the checking status.
- (c) FD-13 records the existing skip policy. `skipped_version` suppresses automatic
  notifications only. A manual check always reports a newer release, including a
  previously skipped version, subject to the in-progress rule above.
