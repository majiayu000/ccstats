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
    (tauri / "Cargo.lock").write_text(lock.format("ccstats") + lock.format("ccstats-desktop"))
    for path in (tauri / "tauri.conf.json", desktop / "package.json"):
        path.write_text(json.dumps({"version": version}))
    (desktop / "package-lock.json").write_text(json.dumps({
        "version": version, "packages": {"": {"version": version}},
    }))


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

    def test_desktop_lock_entries(self):
        version = "0.14.0"
        for entry in ("ccstats", "root package"):
            for stale in ("0.13.0", None):
                with self.subTest(entry=entry, stale=stale), tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    fixture(root, version)
                    (root / "CHANGELOG.md").write_text("## [0.14.0]\n")
                    if entry == "ccstats":
                        path = root / "desktop/src-tauri/Cargo.lock"
                        block = '[[package]]\nname = "ccstats"\nversion = "0.14.0"\n'
                        path.write_text(path.read_text().replace(
                            block, block.replace(version, stale) if stale is not None else ""
                        ))
                    else:
                        path = root / "desktop/package-lock.json"
                        lock = json.loads(path.read_text())
                        if stale is None:
                            del lock["packages"][""]
                        else:
                            lock["packages"][""]["version"] = stale
                        path.write_text(json.dumps(lock))
                    result = subprocess.run(
                        ["sh", str(CHECKER)], cwd=root, capture_output=True, text=True,
                        env={**os.environ, "GITHUB_REF_NAME": f"v{version}"},
                    )
                    self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                    self.assertIn(f"{path.relative_to(root).as_posix()} ({entry})", result.stderr)
