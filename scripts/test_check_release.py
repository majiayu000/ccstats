"""Exercise the release checker with synthetic, internally consistent metadata."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path


CHECKER = Path(__file__).resolve().with_name("check-release.sh")


def fixture(root, version):
    crate = f'[package]\nversion = "{version}"\n'
    lock = '[[package]]\nname = "{}"\nversion = "' + version + '"\n'
    desktop = root / "desktop"
    tauri = desktop / "src-tauri"
    tauri.mkdir(parents=True)
    (root / "Cargo.toml").write_text(crate)
    (root / "Cargo.lock").write_text(lock.format("ccstats"))
    (tauri / "Cargo.toml").write_text(
        crate + f'[dependencies]\nccstats = {{ version = "{version}" }}\n'
    )
    (tauri / "Cargo.lock").write_text(lock.format("ccstats-desktop"))
    for path in (tauri / "tauri.conf.json", desktop / "package.json", desktop / "package-lock.json"):
        path.write_text(json.dumps({"version": version}))


class ReleaseChangelog(unittest.TestCase):
    def test_literal_version_heading(self):
        cases = [
            ("0.14.0", "## [0.14.0]", True),
            ("0.14.0", "## [0.14.0] - 2026-01-01", True),
            ("0.14.0", "## [0x14x0]", False),
            ("0.14.0-rc.1", "## [0.14.0-rc11]", False),
            ("0.14.0+desktop.1", "## [0.14.0+desktop.1] - 2026-01-01", True),
            ("0.14.0", "## [0.14.0]extra", False),
        ]
        for version, heading, valid in cases:
            with self.subTest(version=version, heading=heading), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                fixture(root, version)
                (root / "CHANGELOG.md").write_text(f"# Changelog\n\n{heading}\n")
                result = subprocess.run(
                    ["sh", str(CHECKER)], cwd=root, capture_output=True, text=True,
                    env={**os.environ, "GITHUB_REF_NAME": f"v{version}"},
                )
                self.assertEqual(result.returncode, 0 if valid else 1, result.stdout + result.stderr)
                if valid:
                    self.assertIn(f"Release metadata validated for v{version}.", result.stdout)
                else:
                    self.assertIn(f"missing a release section for [{version}]", result.stderr)
