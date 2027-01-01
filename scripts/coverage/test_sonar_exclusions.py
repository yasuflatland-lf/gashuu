import os
from pathlib import Path
import re
import subprocess
import sys
import unittest

from scope import is_coverage_source

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = Path(__file__).with_name("sonar_exclusions.py")


def sonar_pattern(pattern):
    regex = (re.escape(pattern)
             .replace(r"\*\*/", "(?:[^/]+/)*")
             .replace(r"\*\*", ".*")
             .replace(r"\*", "[^/]*")
             .replace(r"\?", "[^/]"))
    return re.compile(regex)


class SonarTests(unittest.TestCase):
    def test_exclusions_match_shared_scope(self):
        result = subprocess.run([sys.executable, SCRIPT], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        line, = result.stdout.splitlines()
        patterns = [sonar_pattern(item) for item in line.split(",")]
        tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT)
        for path in tracked.decode().split("\0")[:-1]:
            excluded = any(pattern.fullmatch(path) for pattern in patterns)
            self.assertEqual(excluded, not is_coverage_source(path), path)

    def test_special_characters_are_single_character_wildcards(self):
        from sonar_exclusions import exclusion_pattern

        self.assertEqual(exclusion_pattern("a b/\t\n'\"*,.txt"), "a?b/??????.txt")

    def test_git_failure_emits_nothing(self):
        result = subprocess.run([sys.executable, SCRIPT], capture_output=True,
                                env=dict(os.environ, GIT_DIR=str(SCRIPT)))
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")

    def test_properties_preserve_full_analysis_scope(self):
        properties = ROOT / "sonar-project.properties"
        self.assertTrue(properties.is_file())
        self.assertCountEqual(
            [line.strip() for line in properties.read_text().splitlines()
             if line.strip() and not line.lstrip().startswith("#")],
            ["sonar.organization=yasuflatland-lf",
             "sonar.projectKey=yasuflatland-lf_gashuu",
             "sonar.rust.lcov.reportPaths=coverage/lcov.info",
             # The only analysis exclusion is copy-paste detection on the
             # bilingual landing copy modules and their fixture.
             "sonar.cpd.exclusions=site/src/content/ja.ts,site/src/content/en.ts,"
             "site/src/content/landing/*.ts,site/src/testing/sampleLandingCopy.ts"],
        )
