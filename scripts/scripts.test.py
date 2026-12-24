#!/usr/bin/env python3
"""The helper scripts report failures instead of hiding them, and find custom target directories."""
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

scripts = Path(__file__).resolve().parent


class VerifyTest(unittest.TestCase):
    def run_verify(self, app):
        """Runs a copy of verify.sh against a stand-in for the app."""
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            (root / "scripts/verify").mkdir(parents=True)
            (root / "scripts/verify.sh").write_text((scripts / "verify.sh").read_text())
            (root / "scripts/verify/one.txt").write_text("exit\n")
            built = root / "built"
            if app is not None:
                (built / "release").mkdir(parents=True)
                (built / "release/rysmo").write_text("#!/bin/sh\n" + app)
                (built / "release/rysmo").chmod(0o755)
            env = {**os.environ, "CARGO_TARGET_DIR": str(built)}
            return subprocess.run(["bash", root / "scripts/verify.sh", "one"], env=env, capture_output=True, text=True)

    def test_a_missing_app_is_an_error(self):
        result = self.run_verify(None)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing", result.stderr)

    def test_a_failing_app_is_an_error_and_shows_its_messages(self):
        result = self.run_verify('echo "[1] log"\necho "no display" >&2\nexit 3\n')
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("[1] log", result.stdout)
        self.assertIn("no display", result.stderr)

    def test_log_lines_are_printed(self):
        result = self.run_verify('echo "[1] log"\necho noise\n')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("[1] log", result.stdout)
        self.assertNotIn("noise", result.stdout)


class WebProfileTest(unittest.TestCase):
    def test_startup_errors_reach_the_profiler(self):
        page = (scripts / "stage-web-profile.py").read_text()
        text = re.search(r"catch\(error\)\{document\.getElementById\('([^']+)'\)\.textContent='([^']*)'", page)
        self.assertIsNotNone(text)
        self.assertIn(f'id="{text[1]}"', page)
        pattern = re.search(r"/\^(\(\?:Cannot start.*?\))/\.test", (scripts / "profile-web.mjs").read_text())[1]
        self.assertRegex(text[2], "^" + pattern)
        self.assertRegex("Cannot start eframe editor: x", "^" + pattern)
        self.assertRegex("WebGPU is unavailable", "^" + pattern)


if __name__ == "__main__":
    unittest.main()
