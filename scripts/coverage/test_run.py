import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


class CoverageRunTest(unittest.TestCase):
    def test_command_and_cleanup(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            script = root / "scripts/coverage/run.sh"
            script.parent.mkdir(parents=True)
            shutil.copy(Path(__file__).with_name("run.sh"), script)
            mise = root / "mise"
            mise.write_text("""#!/bin/sh
set -eu
test ! -e coverage/raw.info
printf '%s\\n' "$MISE_ENV" "$@" > invocation
if [ "$STATUS" = 0 ]; then echo fresh > coverage/raw.info; fi
exit "$STATUS"
""")
            mise.chmod(0o755)
            raw = root / "coverage/raw.info"
            for status in (0, 42):
                result = subprocess.run(
                    [script], cwd=script.parent,
                    env={"PATH": f"{root}:/usr/bin:/bin", "STATUS": str(status)},
                )
                self.assertEqual(result.returncode, status)
                self.assertEqual(
                    (root / "invocation").read_text().splitlines(),
                    "coverage exec -- cargo llvm-cov nextest -p gashuu-core -p gashuu "
                    "--features gashuu-core/testing --profile ci --lcov "
                    "--output-path coverage/raw.info".split(),
                )
                if status == 0:
                    self.assertEqual(raw.read_text(), "fresh\n")
                else:
                    self.assertFalse(raw.exists())
