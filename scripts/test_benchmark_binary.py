"""Resolve the benchmark target without launching either Cargo or ccstats."""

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

    def test_build_target_uses_cargo_reported_executable(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            name = "ccstats.exe" if os.name == "nt" else "ccstats"
            stale = root / "target/release" / name
            stale.parent.mkdir(parents=True)
            stale.touch()
            actual = root / "target/custom-host/release" / name

            def artifact(kind, binary):
                return json.dumps({
                    "reason": "compiler-artifact",
                    "target": {"name": "ccstats", "kind": [kind]},
                    "executable": str(binary),
                })

            for overrides in (
                {"CARGO_BUILD_TARGET": "x86_64-unknown-linux-gnu"},
                {"CARGO_BUILD_TARGET": "host-tuple"},
                {"CARGO_BUILD_TARGET_DIR": "redirected output"},
                {"CARGO_BUILD_TARGET_DIR": str(root / "absolute output")},
                {"CARGO_TARGET_DIR": "one", "CARGO_BUILD_TARGET_DIR": "two"},
            ):
                with (
                    self.subTest(overrides=overrides),
                    patch.object(benchmark, "__file__", str(root / "scripts/benchmark.py")),
                    patch.dict(os.environ, overrides, clear=True),
                    patch.object(sys, "argv", [
                        "benchmark.py", "--iters", "1", "--warmup", "0", "--json",
                        "--claude-files", "1", "--claude-lines", "2",
                        "--codex-files", "1", "--codex-events", "1",
                    ]),
                    patch.object(benchmark.subprocess, "run") as build,
                    patch.object(benchmark, "benchmark", return_value={}) as measure,
                    redirect_stdout(io.StringIO()),
                ):
                    build.return_value.stdout = "\n".join([
                        artifact("lib", stale), artifact("bin", actual),
                    ])
                    self.assertEqual(benchmark.main(), 0)
                    build.assert_called_once_with(
                        ["cargo", "build", "--release", "--bin", "ccstats",
                         "--message-format=json-render-diagnostics"],
                        cwd=root, check=True, stdout=benchmark.subprocess.PIPE, text=True,
                    )
                    self.assertEqual(measure.call_args.args[0], actual)
