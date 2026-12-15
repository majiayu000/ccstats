"""Reject empty or silently truncated benchmark workloads before any build."""

import io
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
from unittest.mock import patch

import benchmark


class BenchmarkSizes(unittest.TestCase):
    def test_invalid_workload_is_a_usage_error_before_build(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            defaults = [
                "benchmark.py", "--iters", "1", "--warmup", "0", "--json",
                "--claude-files", "1", "--claude-lines", "2",
                "--codex-files", "1", "--codex-events", "1",
            ]
            for option, value in [
                ("--claude-lines", "3"), ("--claude-lines", "0"),
                ("--iters", "0"), ("--warmup", "-1"),
                ("--claude-files", "0"), ("--codex-files", "-1"),
                ("--codex-events", "0"),
            ]:
                errors = io.StringIO()
                with (
                    patch.object(benchmark, "__file__", str(root / "scripts/benchmark.py")),
                    patch.object(sys, "argv", [*defaults, option, value]),
                    patch.object(benchmark.subprocess, "run") as run,
                    patch.object(benchmark, "generate_claude_dataset") as generate,
                    redirect_stdout(io.StringIO()),
                    redirect_stderr(errors),
                ):
                    run.return_value.returncode = 0
                    with self.assertRaises(SystemExit, msg=option) as status:
                        benchmark.main()
                    self.assertEqual(status.exception.code, 2)
                    self.assertIn(option, errors.getvalue())
                    run.assert_not_called()
                    generate.assert_not_called()
