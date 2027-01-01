# Quality gates

Reference doc migrated from the CLAUDE.md "Quality gates" section.
A change is not done until ALL gates are green.

### The three cargo gates (run before calling any change done)

```bash
mise exec -- cargo fmt --check
mise exec -- cargo clippy --workspace --all-targets -- -D warnings
mise exec -- cargo nextest run --workspace --profile ci
```

This is the canonical form and stays canonical: CI runs the gates as separate steps across separate jobs on purpose, so each one reports its own red/green.

### Fast local path: `mise run gates` (all five blocking gates in parallel)

The three cargo gates and the two bash harnesses (`check-tokens`, `check-docs`) are mutually independent, so `mise run gates` fans all five out concurrently via mise's `depends`. Each gate is also a task on its own (`check-fmt`, `check-clippy`, `check-tests`, `check-tokens`, `check-docs`) when you only want one:

```bash
mise run gates         # all five, concurrently
mise run check-clippy  # just one
```

Wall clock, measured in a worktree with warm target directories after `touch crates/gashuu-core/src/lib.rs` (18 cores, median of 6 reps, machine sharing CPU with two other compile jobs):

| mode | wall |
| --- | --- |
| serial: the five commands one after another | 9.8 s |
| all five concurrent, clippy sharing the default target dir | 8.2 s |
| `mise run gates` — clippy on its own `--target-dir target/clippy` | 5.5 s |

The original measurement on an idle machine recorded 12 s / 10 s / 7 s for the same three strategies applied to the three cargo gates alone, so those figures are not row-for-row comparable with the five-gate ones above (the two bash harnesses add ~0.5 s serially and nothing measurable in parallel). Both runs agree on the point: naive concurrency is a marginal win, and giving clippy its own target directory is what turns it into a ~1.8x one. Individual warm-incremental costs here: `fmt --check` 0.2 s, clippy 3.6-4.0 s, `nextest run` 6.0 s (915 tests themselves 1.2 s), `check-tokens` 0.2 s, `check-docs` 0.3 s.

**Why clippy needs its own `--target-dir`.** Cargo takes an exclusive build lock on a target directory, so clippy and nextest sharing the default one serialize on that lock and most of the parallelism evaporates. The separate directory is about the lock only — clippy and test artifacts do **not** invalidate each other's fingerprints (`nextest run --no-run` straight after clippy, and clippy straight after a test build, are both near-instant in a shared directory).

**Disk cost, not a leak.** `target/clippy` is a second check-only artifact tree: measured 1.5 GB here, inside a 5.1 GB `target/`. It is covered by the existing `/target/` line in `.gitignore` (`git check-ignore -v target/clippy` confirms). Seeing it appear is expected — do not go hunting for a stale-artifact bug.

**Fan-out width.** mise bounds concurrent dependencies by its `jobs` setting, which is 8 by default (`mise run --help` still advertises 4; `mise settings get jobs` is authoritative). Anything >= 5 gives full fan-out; a lower value only costs wall time, never correctness, which is why the repo does not pin `jobs` — that same knob also caps tool-install concurrency.

**Usable as a pre-commit gate.** A single failing dependency fails `mise run gates` with a non-zero exit code and the aggregate's own body never runs (verified by rigging `check-docs` to fail via its `CHECK_DOCS_ROOT` fixture seam: aggregate exit 1).

**No `mise exec --` prefix inside a task body.** mise runs task bodies in the activated tool environment — it exports `RUSTUP_TOOLCHAIN=1.100.0` and prepends the `cargo-nextest` install directory to `PATH` — so the bare `cargo` in these tasks *is* the pinned toolchain. Commands you type by hand are a different case and still need `mise exec --` (see CLAUDE.md).

### Token-drift guard (blocking)

`scripts/check-tokens.sh` fails on any raw color hex (`#rgb`..`#rrggbbaa`) found in `crates/gashuu/ui/` scanned RECURSIVELY (every `*.slint`, including `ui/components/` and any future subdirectory) except `Theme.slint`. It is color-hex only — length/size literals are NOT policed. It runs in CI (the `docs` job) and via `mise run check-tokens`, and is unconditionally blocking for the whole UI (no allowlist). On a hit, move the value into `Theme.slint` and reference the token.

### Always run cargo fmt after editing

**Always run `cargo fmt` after editing — not just the tests.** Code that compiles and passes `nextest` can still fail the CI `fmt --check` gate (e.g. compact struct/expr literals exceeding rustfmt's default width). Skipping fmt is the easiest way to land a red CI here.

### Clippy runs with -D warnings

Clippy runs with `-D warnings`; a warning is a build failure.

### Linux coverage for gashuu-core and gashuu

The Slint-free `core` job and the per-OS `app` jobs run the blocking tests independently.
On every pull request and push to `main`, `rust-coverage` measures which lines the headless
suite exercises in both crates on Linux. It needs no display server. Interactive UI
behavior still requires the manual checks below.

To reproduce the report, install Python 3, mise, rustup, dav1d and the Linux Slint
[system libraries](toolchain.md). On Ubuntu, install `libdav1d-dev` for dav1d.
Run these commands from the repository root.

```bash
MISE_ENV=coverage mise install
mise exec -- rustup component add llvm-tools-preview
python3 -m unittest discover -s scripts/coverage -p 'test_*.py'
scripts/coverage/run.sh
python3 scripts/coverage/prepare.py --input coverage/raw.info --output coverage/lcov.info
sha256sum coverage/lcov.info
```

`run.sh` sets `MISE_ENV=coverage` and runs the pinned cargo-llvm-cov with the CI nextest
profile. It writes `coverage/raw.info`. The validator applies the scope in
`scripts/coverage/scope.py` and rejects reports that lack executable line records
for either crate. It does not require any lines to be hit. It prints file and line
counts per crate. For a headless app example, check the `visible_pages` lines in the
`crates/gashuu/src/thumbnail_strip.rs` record.

The coverage scope includes wasm32-only code such as `crates/gashuu/src/platform/web/font.rs`.
The Linux `rust-coverage` job never compiles this code, so it is absent from the LCOV
report and counts neither as covered nor as uncovered.

Only after tests and validation pass does CI publish `lcov.info` at the root of the
`rust-coverage-lcov` artifact. Download that artifact from the same run into `coverage/`
and compare `sha256sum coverage/lcov.info` with the digest in the producer log.

### SonarQube Cloud cutover and rollback

The `sonar` job imports the shared `coverage/lcov.info`. Only coverage exclusions
come from `scripts/coverage/scope.py`. Static analysis still includes shell scripts
and GitHub Actions workflows. The only other exclusion is copy-paste detection
for `site/src/content/ja.ts`, `site/src/content/en.ts`,
`site/src/content/landing/*.ts` and `site/src/testing/sampleLandingCopy.ts`
because Japanese and English landing page copy shares the same structure by design.

**Authentication.** CI stores no Sonar or Codecov token. The `sonar`, `codecov` and
`test-results` jobs authenticate with GitHub OIDC and are the only CI jobs granted
`id-token: write`. Keep that permission out of jobs that build or test code, because
dependency build scripts there could request tokens too. SonarQube Cloud trusts every
workflow on every branch of this repository, so the job boundary is the only restriction.

**Admin setup.** An admin completes these steps in order. The `sonar` job fails with
`Access denied` while secretless analysis is disabled.

1. Confirm that [yasuflatland-lf_gashuu](https://sonarcloud.io/dashboard?id=yasuflatland-lf_gashuu)
   is bound to this GitHub repository.
2. In **Administration → Analysis Method**, disable **Automatic Analysis**.
   Wait for any automatic scans to finish to avoid duplicate analyses.
3. As an organization admin, turn on **Enable secretless analysis for GitHub Actions** under
   **Administration → Organization settings → Analysis**. Codecov needs no equivalent setting.

**Verify the cutover.**

1. Establish a scanned `main` baseline. For the same commit, compare the SHA-256
   logged by `rust-coverage` and `sonar`. Confirm the digests match, the scanner
   reports no unresolved source paths and Sonar imported both `gashuu-core` and `gashuu`.
   Compare files in Sonar's coverage scope with the canonical LCOV `SF:` records and per-crate
   counts. Provider percentages can differ.
2. Check a trusted PR that changes executable Rust lines. Confirm
   `new_lines_to_cover` is positive and a known tested line shows as covered.
   Workflow-only or lockfile-only changes cannot verify this.
3. Confirm one Sonar result per revision and a visible quality gate on both
   analyses. Check that shell scripts and workflows appear in the analyzed files.
4. On a fork PR, verify tests and coverage run without OIDC and the `sonar`
   job logs the digest and a warning, skips publishing and succeeds. Any other PR
   that cannot request an OIDC token follows the same path. Codecov uploads from
   forks are tokenless.
5. Record post-merge evidence on [issue #956](https://github.com/yasuflatland-lf/gashuu/issues/956).
   Link the main and PR analyses and CI runs, include the commit and digests,
   and identify the tested line. Add PR evidence when a suitable change lands.

**Rollback.** First merge a PR disabling the `sonar` job. Wait for all in-flight
CI scans to finish. Only then re-enable **Automatic Analysis** under
**Administration → Analysis Method**. Automatic Analysis cannot import Rust coverage.

### UI interaction behavior (coverage-exempt)

UI interaction and timing/positioning behavior — auto-hide chrome fade timing, scrubber popover positioning, live drag-preview — is coverage-exempt and verified by manual observation (same policy as dialogs and the thumbnail strip). Only the headless logic behind such UI (e.g. `scrub_fraction_to_page`, `preview_is_double`) is unit-tested; pure mapping/decision functions are extracted specifically so they can be tested without a display server.

A function returning `ModelRc<T>` is ALSO headlessly testable, not "untestable UI": use `slint::Image::default()` for `image` fields (constructs with no backend) and assert via the `slint::Model` trait — `row_count()` and `row_data(i)`. So model-mapping logic (e.g. `build_carousel_model`'s 0-based `last_page` → 1-based `current` conversion) gets unit tests, not a coverage exemption. Precedent: `crates/gashuu/src/thumbnail_strip.rs`.

### Exercise production behavior in UI tests

Use the production open path for open behavior and `install_opened` for viewer installation
invariants. The test-only `ViewerState::open_path` can set up a book for dialog and persistence
tests. When asserting the stored resume position, use `view_sync::stored_resume` so a missing
book fails the assertion even if the expected position is zero.

### Accepted uncovered lines (cache.rs, settings.rs)

`cache.rs` is ~95% because the rayon background-thread paths cannot be exercised deterministically — specifically `spawn_prefetch` (fire-and-forget), the dropped-prefetch-error path, and the `InFlightGuard` poisoned-lock recovery branch. `settings_store.rs` / `library_store.rs` cannot reach 100% because the `default_location()` `NoConfigDir` / `NoDataDir` branch cannot be triggered on a normal OS with a home directory. Both sets of uncovered lines receive the same accepted treatment: do not chase them with `sleep`-based or environment-manipulation tests; they will make CI flaky.
