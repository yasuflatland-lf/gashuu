import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().with_name("prepare.py")
CORE = "crates/gashuu-core/src/lib.rs"
APP = "crates/gashuu/src/update/install.rs"


def record(path, body="DA:1,0\n", prefix=""):
    return f"{prefix}SF:{path}\n{body}end_of_record\n"


BOTH = record(CORE) + record(APP)


class PrepareTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name) / "repo"
        self.raw = self.root / "raw.info"
        self.output = self.root / "coverage/lcov.info"
        # Keep fixture Git operations isolated even when running from a Git hook.
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        source = "fn production() {}\n#[cfg(test)] mod tests {}\n"
        for path in (CORE, APP):
            file = self.root / path
            file.parent.mkdir(parents=True)
            file.write_text(source)

        def git(*args, data=None):
            return subprocess.check_output(
                ["git", *args], cwd=self.root, env=self.env, text=True, input=data
            ).strip()

        git("init", "-q")
        blob = git("hash-object", "-w", "--stdin", data=source)
        git("update-index", "--index-info",
            data=f"100644 {blob}\t{CORE}\n100644 {blob}\t{APP}\n")

    def run_cli(self, output=None, *, input_path=None, umask=-1):
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--input", str(input_path or self.raw.name),
             "--output", str(output or self.output)],
            cwd=self.root, env=self.env, capture_output=True, text=True, umask=umask,
        )

    def test_sorted_normalized_records_and_da_summary(self):
        alias = self.root / "alias"
        alias.symlink_to(self.root, target_is_directory=True)
        body = (
            "VER:abc\nFN:1,f\nFNDA:2,f\nFNF:1\nFNH:1\nFNL:0,1,2\nFNA:0,2,f\n"
            "BRDA:1,0,0,-\nBRF:1\nBRH:0\nMCDC:1,1,0\nMCF:1\nMCH:0\n"
            "DA:1,2,checksum\nDA:2,0\nLF:7\nLH:6\n"
        )
        app = record(alias / APP, body, "TN:ui SF:install\n")
        core = record("./crates/../" + CORE, prefix="TN:\n")
        dropped = "".join(record(path, prefix="TN:drop\n") for path in (
            "../" + APP, "crates/gashuu-worker/src/main.rs",
            "crates/gashuu/src/generated/ui.rs", "crates/gashuu/src/tests.rs",
        ))
        expected = record(CORE, prefix="TN:\n") + record(APP, body, "TN:ui SF:install\n")
        for raw in (app + dropped + core, core + dropped + app):
            self.raw.write_text(raw)
            result = self.run_cli()
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(self.output.read_bytes(), expected.encode())
            self.assertIn("gashuu-core: 1 files, 1 lines found, 0 lines hit", result.stdout)
            self.assertIn("gashuu: 1 files, 2 lines found, 1 lines hit", result.stdout)

    def test_preserves_crlf_and_zero_hit_records(self):
        data = BOTH.replace("\n", "\r\n").encode()
        self.raw.write_bytes(data)
        result = self.run_cli()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.output.read_bytes(), data)

    def test_unterminated_last_record_sorts_first_with_its_own_newline(self):
        for newline in ("\n", "\r\n"):
            with self.subTest(newline=newline):
                core = record(CORE).replace("\n", newline)
                app = record(APP).replace("\n", newline)
                self.raw.write_bytes((app + core.removesuffix(newline)).encode())
                result = self.run_cli()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.output.read_bytes(), (core + app).encode())

    @unittest.skipUnless(os.name == "posix", "requires POSIX umask")
    def test_output_mode_respects_umask(self):
        self.raw.write_text(BOTH)
        for mask, mode in ((0o022, 0o644), (0o027, 0o640)):
            with self.subTest(mask=mask):
                result = self.run_cli(umask=mask)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.output.stat().st_mode & 0o777, mode)

    def assert_rejected(self, data):
        if data is not None:
            self.raw.write_bytes(data)
        self.output.parent.mkdir(exist_ok=True)
        self.output.write_text("stale")
        result = self.run_cli()
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(result.stderr.strip())
        self.assertNotIn("Traceback", result.stderr)
        self.assertFalse(self.output.exists())
        return result.stderr

    def test_missing_empty_undecodable_and_truncated(self):
        for data in (None, b"", BOTH.encode() + b"\xff\n", BOTH[:-2].encode(),
                     BOTH[:-1].encode() + b" ", BOTH.encode() + b"SF:other.rs",
                     BOTH.encode() + b"SF:other.rs\nDA:1,1\n"):
            with self.subTest(data=data):
                self.assert_rejected(data)

    def test_invalid_record_structure_and_fields(self):
        for bad in (
            "DA:1,1\n", "end_of_record\n", "SF:a\nSF:b\nend_of_record\n",
            record(""), record("other.rs", "UNKNOWN:1\n"), "TN:dangling\n",
            *(record("other.rs", line + "\n") for line in (
                "DA:1", "DA:x,1", "DA:1,x", "DA:1,2,a,b", "DA:0,1",
                "DA:1,-1", "LF:x", "LH:1.1",
            )),
        ):
            with self.subTest(bad=bad):
                self.assert_rejected((BOTH + bad).encode())

    def test_each_crate_needs_executable_lines(self):
        for raw in (record(APP), record(CORE), record(APP) + record(CORE, "LF:1\n"),
                    record(CORE) + record(APP, "") + record("crates/gashuu/src/tests.rs")):
            with self.subTest(raw=raw):
                self.assert_rejected(raw.encode())

    def test_duplicate_normalized_source(self):
        self.assert_rejected((BOTH + record(self.root / APP)).encode())

    def test_untracked_and_missing_sources(self):
        new = "crates/gashuu/src/new.rs"
        (self.root / new).touch()
        error = self.assert_rejected((BOTH + record(new)).encode())
        self.assertIn(new, error)
        self.assertIn("git add", error)
        (self.root / CORE).unlink()
        self.assertIn(CORE, self.assert_rejected(BOTH.encode()))

    def assert_path_rejected(self, result):
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertTrue(result.stderr.startswith("prepare.py: "), result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_paths_outside_repository_leave_files_untouched(self):
        outside = self.root.parent / "repo-other"
        outside.mkdir()
        report = outside / "report.info"
        directory = self.root / "external"
        directory.symlink_to(outside, target_is_directory=True)
        link = self.root / "link.info"
        link.symlink_to(report)
        self.raw.write_text(BOTH)
        self.output.parent.mkdir()
        for path in (report, "../repo-other/report.info", directory / report.name, link):
            for option in ("input", "output"):
                with self.subTest(path=path, option=option):
                    report.write_text(record(APP) + record(CORE))
                    self.output.write_text("stale")
                    result = self.run_cli(input_path=path) if option == "input" else self.run_cli(path)
                    self.assert_path_rejected(result)
                    self.assertIn("repository root", result.stderr)
                    self.assertEqual(report.read_text(), record(APP) + record(CORE))
                    self.assertEqual(self.output.read_text(), "stale")
                    self.assertTrue(link.is_symlink())

        self.assert_path_rejected(self.run_cli(directory / "new/report.info"))
        self.assertFalse((outside / "new").exists())

    def test_output_symlink_preserves_link_and_tracked_target(self):
        self.raw.write_text(BOTH)
        target = self.root / CORE
        original = target.read_bytes()
        self.output.parent.mkdir()
        self.output.symlink_to(target)
        result = self.run_cli()
        self.assert_path_rejected(result)
        self.assertIn("symlink", result.stderr)
        self.assertTrue(self.output.is_symlink())
        self.assertEqual(target.read_bytes(), original)

    def test_absolute_paths_through_repository_alias(self):
        alias = self.root.parent / "alias"
        alias.symlink_to(self.root, target_is_directory=True)
        self.raw.write_text(BOTH)
        result = self.run_cli(alias / "coverage/lcov.info", input_path=alias / "raw.info")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.output.read_text(), BOTH)

    def test_same_file_is_never_deleted(self):
        self.raw.write_text(BOTH)
        alias = self.root / "alias.info"
        alias.hardlink_to(self.raw)
        for output in (self.raw, alias):
            result = self.run_cli(output)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("same file", result.stderr)
            self.assertEqual(output.read_text(), BOTH)
            self.assertEqual(self.raw.read_text(), BOTH)
