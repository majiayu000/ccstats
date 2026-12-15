"""Resolve the benchmark target without launching either Cargo or ccstats."""

import io
import os
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

import benchmark


class BenchmarkTarget(unittest.TestCase):
    def test_custom_target_dir_wins_over_stale_default(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            executable = "ccstats.exe" if os.name == "nt" else "ccstats"
            default = root / "target/release" / executable
            default.parent.mkdir(parents=True)
            default.touch()
            argv = [
                "benchmark.py", "--iters", "1", "--warmup", "0", "--json",
                "--claude-files", "1", "--claude-lines", "2",
                "--codex-files", "1", "--codex-events", "1",
            ]
            for target, needs_build in [
                ("artifacts", False),
                (str(root / "custom build"), True),
                ("", False),
            ]:
                binary = root / (target or "target") / "release" / executable
                if not needs_build:
                    binary.parent.mkdir(parents=True, exist_ok=True)
                    binary.touch()
                with (
                    patch.object(benchmark, "__file__", str(root / "scripts/benchmark.py")),
                    patch.dict(os.environ, {"CARGO_TARGET_DIR": target}, clear=True),
                    patch.object(sys, "argv", argv),
                    patch.object(benchmark.subprocess, "run") as build,
                    patch.object(benchmark, "benchmark", return_value={}) as measure,
                    redirect_stdout(io.StringIO()),
                ):
                    self.assertEqual(benchmark.main(), 0)
                    self.assertEqual(measure.call_args.args[0], binary)
                    self.assertEqual(build.call_count, int(needs_build))
                    if needs_build:
                        self.assertEqual(build.call_args.kwargs["cwd"], root)
