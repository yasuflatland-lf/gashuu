import unittest
from pathlib import Path

from scope import TEST_DOUBLES, is_coverage_source


class ScopeTests(unittest.TestCase):
    def test_production_paths(self):
        for path in (
            "crates/gashuu-core/src/lib.rs",
            "crates/gashuu/src/update/install.rs",
            "crates/gashuu/src/backend/web_client.rs",
            "crates/gashuu/src/picker/web.rs",
            "crates/gashuu-core/src/backend/fake.rs",
            "crates/gashuu/src/latest_tests_helper.rs",
        ):
            self.assertTrue(is_coverage_source(path), path)

    def test_only_normalized_rust_paths_under_exact_roots(self):
        for path in (
            "", "/crates/gashuu/src/main.rs", "./crates/gashuu/src/main.rs",
            "crates/gashuu/src/../main.rs", "crates/gashuu/src/./main.rs",
            "crates/gashuu/src//main.rs", "crates/gashuu/src/a\\main.rs",
            "crates/gashuu/src/ui.slint", "crates/gashuu/src-old/main.rs",
            "crates/gashuu-worker/src/main.rs", "crates/gashuu-core-extra/src/lib.rs",
            "vendor/crates/gashuu/src/main.rs", "crates/gashuu/build.rs",
        ):
            self.assertFalse(is_coverage_source(path), path)

    def test_exclusions(self):
        for name in (
            "tests/unit.rs", "tests.rs", "foo_tests.rs", "test_fixtures.rs",
            "test_support.rs", "build.rs", "generated/ui.rs", "ui.generated.rs",
            "ui_generated.rs", "generated.rs",
        ):
            path = "crates/gashuu-core/src/sub/" + name
            self.assertFalse(is_coverage_source(path), path)
        self.assertFalse(is_coverage_source("crates/gashuu/src/backend/fake.rs"))
        self.assertFalse(is_coverage_source("crates/gashuu/src/recording_thumb_store.rs"))

    def test_test_doubles_still_exist(self):
        root = Path(__file__).resolve().parents[2]
        for path in TEST_DOUBLES:
            self.assertTrue((root / path).is_file(), path)
