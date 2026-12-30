"""Shared Rust coverage policy for normalized repository-relative paths."""

CRATES = ("gashuu-core", "gashuu")
ROOTS = tuple(f"crates/{crate}/src/" for crate in CRATES)

# These modules are declared only under #[cfg(test)] despite their filenames.
TEST_DOUBLES = frozenset({
    "crates/gashuu/src/recording_thumb_store.rs",
    "crates/gashuu/src/backend/fake.rs",
})


def is_coverage_source(path: str) -> bool:
    if not path.startswith(ROOTS) or not path.endswith(".rs"):
        return False
    if "\\" in path or "\0" in path or path in TEST_DOUBLES:
        return False
    *directories, name = path.split("/")
    if any(part in ("", ".", "..", "tests", "generated") for part in directories):
        return False
    return name not in (
        "tests.rs", "test_fixtures.rs", "test_support.rs", "build.rs", "generated.rs",
    ) and not name.endswith(("_tests.rs", ".generated.rs", "_generated.rs"))
