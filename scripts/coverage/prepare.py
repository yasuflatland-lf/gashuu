"""Validate and normalize an LLVM LCOV report from the repository root."""

import argparse
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field
from pathlib import Path

if __package__:
    from .scope import CRATES, is_coverage_source
else:
    from scope import CRATES, is_coverage_source


OTHER_TAGS = {
    "VER", "FN", "FNDA", "FNF", "FNH", "FNL", "FNA",
    "BRDA", "BRF", "BRH", "MCDC", "MCF", "MCH",
}


@dataclass
class Record:
    source: str
    test_name: str
    newline: str
    body: list[str] = field(default_factory=list)
    found: int = 0
    hit: int = 0


def parse_records(lines: Iterable[str]) -> Iterator[Record]:
    """Validate even records that will later be excluded from coverage."""
    record = None
    test_name = ""
    number = 0
    for number, line in enumerate(lines, 1):
        text = line.removesuffix("\n").removesuffix("\r")
        if not line.endswith("\n") and text != "end_of_record":
            raise ValueError(f"line {number}: truncated final line")
        tag, colon, value = text.partition(":")
        if text == "end_of_record":
            if record is None:
                raise ValueError(f"line {number}: end_of_record without SF")
            record.body.append(text + record.newline)
            yield record
            record = None
        elif not colon:
            raise ValueError(f"line {number}: missing LCOV tag delimiter")
        elif tag == "TN" and record is None and not test_name:
            test_name = line
        elif tag == "SF":
            if record is not None or not value:
                raise ValueError(f"line {number}: nested or empty SF")
            record = Record(value, test_name, line[len(text):])
            test_name = ""
        elif record is None:
            raise ValueError(f"line {number}: expected SF before {tag}")
        else:
            if tag == "DA":
                match = re.fullmatch(r"([0-9]+),([0-9]+)(?:,[^,]+)?", value)
                if not match or int(match[1]) == 0:
                    raise ValueError(f"line {number}: invalid DA: {value}")
                record.found += 1
                record.hit += int(match[2]) > 0
            elif tag in ("LF", "LH"):
                if not re.fullmatch(r"[0-9]+", value):
                    raise ValueError(f"line {number}: invalid {tag}: {value}")
            elif tag not in OTHER_TAGS:
                raise ValueError(f"line {number}: unexpected tag {tag}")
            record.body.append(line)

    if not number:
        raise ValueError("empty LCOV input")
    if record is not None:
        raise ValueError(f"missing end_of_record for {record.source}")
    if test_name:
        raise ValueError("missing SF after TN")


def select_records(records: Iterable[Record], root: Path, tracked: set[str]) -> dict[str, Record]:
    root = root.resolve()
    selected = {}
    for record in records:
        file = (root / record.source).resolve()
        if not file.is_relative_to(root):
            continue
        path = file.relative_to(root).as_posix()
        if not is_coverage_source(path):
            continue
        if path not in tracked or not file.is_file():
            raise ValueError(f"{path} is missing or untracked (use git add for new files)")
        if path in selected:
            raise ValueError(f"duplicate source: {path}")
        selected[path] = record
    return selected


def summarize(records: dict[str, Record]) -> list[str]:
    summaries = []
    for crate in CRATES:
        files = [r for path, r in records.items() if path.split("/")[1] == crate]
        found = sum(r.found for r in files)
        hit = sum(r.hit for r in files)
        if not found:
            raise ValueError(f"{crate} has no executable lines (DA records)")
        summaries.append(f"{crate}: {len(files)} files, {found} lines found, {hit} lines hit")
    return summaries


def write_report(output: Path, records: dict[str, Record]) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as directory:
        staged = Path(directory) / "report.info"
        with staged.open("w", encoding="utf-8", newline="") as temp:
            for path, record in sorted(records.items()):
                temp.write(record.test_name)
                temp.write(f"SF:{path}{record.newline}")
                temp.writelines(record.body)
        os.replace(staged, output)


def report_path(path: Path, option: str) -> Path:
    root = os.path.realpath(os.getcwd())
    joined = os.path.join(root, path)
    resolved = os.path.realpath(joined)
    if not resolved.startswith(root + os.sep):
        raise ValueError(f"{option} must resolve inside the repository root")
    if option == "--output":
        # Allow links in the parent path, but never unlink a final link's target.
        parent, name = os.path.split(joined)
        if os.path.join(os.path.realpath(parent), name) != resolved or os.path.islink(resolved):
            raise ValueError("--output must not be a symlink")
    return Path(resolved)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    try:
        source = report_path(args.input, "--input")
        output = report_path(args.output, "--output")
        if source.exists() and output.exists() and source.samefile(output):
            raise ValueError("input and output are the same file")
        output.unlink(missing_ok=True)
        with source.open(encoding="utf-8", newline="") as raw:
            paths = subprocess.check_output(["git", "ls-files", "-z"])
            tracked = set(os.fsdecode(paths).split("\0"))
            records = select_records(parse_records(raw), Path.cwd(), tracked)
        summaries = summarize(records)
        write_report(output, records)
        print(*summaries, sep="\n")
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f"prepare.py: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
