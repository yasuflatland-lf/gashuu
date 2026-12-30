# Rust coverage

Run from the repository root with Python 3.10 or later and Git.
Both paths must resolve inside the repository, and the output file cannot be a symlink.

```sh
python3 scripts/coverage/prepare.py --input coverage/raw.info --output coverage/lcov.info
```

The command resolves source paths against the repository root, drops external
and excluded sources, and sorts records by repository-relative path. It rewrites
only the `SF:` path, using forward slashes. Zero-hit lines stay in the report.

Each crate needs at least one executable line. The summary counts files,
lines found and lines hit from the selected records. Each `DA:` entry counts
as one line found and a positive count means a hit. LLVM's `LF:` and `LH:`
totals can differ. There is no coverage percentage threshold.

Malformed input, duplicate sources and missing or untracked in-scope files
fail validation. The command removes stale output before validation and
publishes the complete report atomically. It refuses to overwrite the input.

## Scope

Include tracked `.rs` files under `crates/gashuu-core/src/` and
`crates/gashuu/src/`, including UI and WebAssembly modules and production
files with inline tests. Exclude the following paths.

- Directories named `tests` or `generated` at any depth
- `tests.rs`, `*_tests.rs`, `test_fixtures.rs`, `test_support.rs` and `build.rs`
- `generated.rs`, `*.generated.rs` and `*_generated.rs`
- The test doubles `crates/gashuu/src/recording_thumb_store.rs` and
  `crates/gashuu/src/backend/fake.rs`

For Sonar, import `is_coverage_source` from `scripts.coverage.scope` and
pass it each normalized repository-relative path from `git ls-files -z '*.rs'`.
Use rejected paths only for `sonar.coverage.exclusions`. Keep those files in
static analysis. The predicate checks names only. The caller supplies tracked paths.

## Tests

```sh
python3 -m unittest discover -s scripts/coverage -p 'test_*.py'
```
