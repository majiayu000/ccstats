"""Exercise the shell installer without staging files or using the network."""
import os
from pathlib import Path
import subprocess
import unittest


INSTALLER = Path(__file__).resolve().parents[1] / "install.sh"
SHIMS = """\
uname() { case "$1" in -s) echo "$TEST_OS";; -m) echo "$TEST_ARCH";; *) return 2;; esac; }
mktemp() { echo 'unexpected staging' >&2; return 98; }
curl() { echo 'unexpected network access' >&2; return 99; }
"""


@unittest.skipUnless(os.name == "posix", "requires a POSIX shell")
class InstallerPlatformTest(unittest.TestCase):
    def test_windows_arm_reports_missing_release_target_before_staging(self):
        script = SHIMS + INSTALLER.read_text(encoding="utf-8")
        for system in ("MINGW64_NT-10.0", "MSYS_NT-10.0", "CYGWIN_NT-10.0"):
            for arch in ("aarch64", "arm64"):
                with self.subTest(system=system, arch=arch):
                    out = subprocess.run(
                        ["sh", "-c", script], capture_output=True, text=True,
                        env={"PATH": os.defpath, "HOME": "/fixture-home", "TEST_OS": system, "TEST_ARCH": arch},
                    )
                    self.assertEqual(out.returncode, 1)
                    self.assertEqual(out.stdout, "")
                    self.assertEqual(out.stderr.strip(), "No prebuilt ccstats CLI is published for Windows ARM64.")


if __name__ == "__main__":
    unittest.main()
