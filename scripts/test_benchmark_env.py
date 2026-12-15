"""Hermetic benchmark command checks: never launch a real CLI."""

import io
import json
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

import benchmark


class BenchmarkInputs(unittest.TestCase):
    def test_benchmark_commands_pin_synthetic_sources(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "target/release/ccstats"
            binary.parent.mkdir(parents=True)
            binary.touch()
            inherited = {
                key: str(root / "ambient" / key)
                for key in (
                    "HOME", "CLAUDE_CONFIG_DIR", "CODEX_HOME", "XDG_CONFIG_HOME",
                    "XDG_CACHE_HOME", "XDG_DATA_HOME",
                )
            }
            argv = [
                "benchmark.py", "--iters", "1", "--warmup", "0", "--json",
                "--claude-files", "1", "--claude-lines", "2",
                "--codex-files", "1", "--codex-events", "1",
            ]
            output = io.StringIO()
            with (
                patch.object(benchmark, "__file__", str(root / "scripts/benchmark.py")),
                patch.dict(os.environ, inherited, clear=True),
                patch.object(sys, "argv", argv),
                patch.object(benchmark.subprocess, "run") as run,
                redirect_stdout(output),
            ):
                run.return_value.returncode = 0
                self.assertEqual(benchmark.main(), 0)
            self.assertEqual(run.call_count, 4)
            self.assertEqual(len(json.loads(output.getvalue())["samples_ms"]), 4)
            for index, call in enumerate(run.call_args_list):
                env = call.kwargs["env"]
                args = call.args[0]
                for key, value in inherited.items():
                    self.assertNotEqual(env[key], value, key)
                home = Path(env["HOME"])
                self.assertEqual(Path(env["CLAUDE_CONFIG_DIR"]), home / ".claude")
                self.assertEqual(Path(env["CODEX_HOME"]), home.parent / "codex-home")
                for key in ("XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME"):
                    self.assertEqual(Path(env[key]).parent, home.parent)
                if index < 2:
                    self.assertIn("--source", args)
                    self.assertEqual(args[args.index("--source") + 1], "claude")
                else:
                    self.assertEqual(args[1], "codex")
                self.assertIn("-O", args)
                self.assertIn("--no-cost", args)
                self.assertFalse(home.parent.exists(), "synthetic workspace was not cleaned up")
