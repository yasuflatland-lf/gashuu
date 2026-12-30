"""Print sonar.coverage.exclusions for the current Git index."""

from pathlib import Path
import re
import subprocess

from scope import is_coverage_source

ROOT = Path(__file__).resolve().parents[2]


def exclusion_pattern(path: str) -> str:
    return re.sub(r"""[\s'",*]""", "?", path)


def main() -> None:
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT)
    paths = tracked.decode().split("\0")[:-1]
    print(",".join(exclusion_pattern(path) for path in paths if not is_coverage_source(path)))


if __name__ == "__main__":
    main()
