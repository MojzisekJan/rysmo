#!/usr/bin/env python3
"""The helper scripts report failures instead of hiding them, and find custom target directories."""
import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
scripts = Path(__file__).resolve().parent


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), scripts / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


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


class FirefoxSmokeTest(unittest.TestCase):
    def test_a_bad_fixture_never_starts_firefox(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root)
            (root / "index.html").write_text("")
            (root / "rysmo_eframe_web_bg.wasm").write_bytes(b"")
            firefox = root / "firefox"
            firefox.write_text(f'#!/bin/sh\necho "$@" >> "{root}/calls"\n')
            firefox.chmod(0o755)
            result = subprocess.run(
                [sys.executable, scripts / "firefox-web-smoke.py", "--dist", root, "--firefox", firefox,
                 "--output-dir", root / "out", "--fixture", root / "missing.rysmo"],
                env={**os.environ, "TMPDIR": str(root)}, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            calls = (root / "calls").read_text() if (root / "calls").exists() else ""
            self.assertNotIn("--headless", calls)
            self.assertEqual(list(root.glob("rysmo-firefox-smoke-*")), [])


    def test_a_camera_the_editor_does_not_report_is_an_error(self):
        restored_camera = load("firefox-web-smoke").restored_camera
        camera = {"distance": 4, "yaw": -0.9}
        reported = {"cameraDistance": "4", "cameraYaw": "-0.9"}
        self.assertEqual(restored_camera(reported, camera), camera)
        for dataset in ({}, {**reported, "cameraYaw": "0"}, {"cameraDistance": "4"}, {"cameraYaw": "-0.9"}):
            with self.assertRaises(RuntimeError):
                restored_camera(dataset, camera)


@unittest.skipUnless(importlib.util.find_spec("PIL"), "Pillow is required to compare screenshots")
class CompareScreenshotsTest(unittest.TestCase):
    def test_screenshots_without_the_model_colour_still_give_a_report(self):
        from PIL import Image
        with tempfile.TemporaryDirectory() as root:
            image = Path(root) / "blank.png"
            Image.new("RGB", (1280, 800), (200, 200, 200)).save(image)
            result = subprocess.run([sys.executable, scripts / "compare-eframe-screenshots.py", image, image],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIsNone(json.loads(result.stdout)["magenta_model_silhouette"]["intersection_over_union"])


class PackagingTest(unittest.TestCase):
    def test_binaries_come_from_the_directory_cargo_built_into(self):
        for name in ("build-android-apk.sh", "build-macos.sh", "build-windows.ps1", "build-ios.sh"):
            text = (scripts / name).read_text()
            self.assertIn("CARGO_TARGET_DIR", text, name)
            self.assertNotRegex(text, r'"(\$ROOT/)?target/[^"]*/(release|portable)/', name)


if __name__ == "__main__":
    unittest.main()
