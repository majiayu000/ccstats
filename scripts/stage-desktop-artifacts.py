#!/usr/bin/env python3
"""Copy the Tauri installer to a stable GitHub Release name and write a SHA-256 sidecar."""

from __future__ import annotations

import argparse
import hashlib
import shutil
import sys
import tempfile
from pathlib import Path

INSTALLER_SUFFIXES = {".dmg", ".msi", ".appimage"}


def canonical_suffix(path: Path) -> str:
    lowered = path.suffix.lower()
    if lowered == ".appimage":
        return ".AppImage"
    if lowered == ".msi":
        return ".msi"
    if lowered == ".dmg":
        return ".dmg"
    raise ValueError(f"unsupported installer suffix: {path}")


def find_installers(search_root: Path) -> list[Path]:
    found = [
        path
        for path in search_root.rglob("*")
        if path.is_file() and path.suffix.lower() in INSTALLER_SUFFIXES
    ]
    return sorted(found)


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def stage(search_root: Path, output_dir: Path, target: str) -> Path:
    installers = find_installers(search_root)
    if len(installers) != 1:
        names = ", ".join(str(path) for path in installers) or "(none)"
        raise SystemExit(
            f"expected exactly one installer under {search_root}, found: {names}"
        )
    source = installers[0]
    if source.stat().st_size == 0:
        raise SystemExit(f"empty installer: {source}")
    suffix = canonical_suffix(source)
    for platform, expected in (
        ("-apple-darwin", ".dmg"),
        ("-pc-windows-msvc", ".msi"),
        ("-unknown-linux-gnu", ".AppImage"),
    ):
        if target.endswith(platform) and suffix != expected:
            raise SystemExit(f"{target} requires {expected}, found {source.name}")
    output_dir.mkdir(parents=True, exist_ok=True)
    destination = output_dir / f"ccstats-desktop-{target}{suffix}"
    if destination.exists() and source.samefile(destination):
        digest = sha256_file(destination)
    else:
        # Keep any previous artifact intact until the streamed copy and digest
        # both succeed. The temporary directory shares the destination filesystem.
        with tempfile.TemporaryDirectory(prefix=".stage-", dir=output_dir) as tmp:
            pending = Path(tmp) / "installer.tmp"
            shutil.copyfile(source, pending)
            digest = sha256_file(pending)
            pending.replace(destination)
    sidecar = output_dir / f"{destination.name}.sha256"
    sidecar.write_bytes(
        f"{digest}  {destination.name}\n".encode("ascii")
    )
    print(destination)
    print(sidecar)
    return destination


def self_test() -> None:
    cases = [
        ("ccstats_0.5.1_aarch64.dmg", "aarch64-apple-darwin", ".dmg"),
        ("ccstats_0.5.1_x64_en-US.msi", "x86_64-pc-windows-msvc", ".msi"),
        ("ccstats_0.5.1_amd64.AppImage", "x86_64-unknown-linux-gnu", ".AppImage"),
    ]
    for filename, target, suffix in cases:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            bundle = root / "bundle"
            bundle.mkdir()
            (bundle / filename).write_bytes(filename.encode("utf-8"))
            staged = stage(bundle, root / "staged", target)
            expected = root / "staged" / f"ccstats-desktop-{target}{suffix}"
            if staged != expected:
                raise SystemExit(f"staged path {staged} != {expected}")
            sidecar = expected.with_name(expected.name + ".sha256")
            digest = sha256_file(expected)
            expected_sidecar = f"{digest}  {expected.name}\n".encode("ascii")
            if sidecar.read_bytes() != expected_sidecar:
                raise SystemExit(f"checksum mismatch for {target}")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        bundle = root / "bundle"
        bundle.mkdir()
        (bundle / "wrong.msi").write_bytes(b"synthetic")
        output = root / "staged"
        try:
            stage(bundle, output, "x86_64-unknown-linux-gnu")
        except SystemExit as error:
            if "requires .AppImage" not in str(error):
                raise
        else:
            raise SystemExit("Linux staging accepted an MSI")
        if output.exists():
            raise SystemExit("mismatched installer created output")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        bundle = root / "bundle"
        bundle.mkdir()
        source = bundle / "empty.AppImage"
        source.touch()
        output = root / "staged"
        try:
            stage(bundle, output, "x86_64-unknown-linux-gnu")
        except SystemExit as error:
            if str(error) != f"empty installer: {source}":
                raise
        else:
            raise SystemExit("staged an empty installer")
        if output.exists():
            raise SystemExit("empty installer created output")
    # Real AppImages are much larger than the checksum buffer. The Python
    # allocation peak must stay below the size of this synthetic installer.
    import tracemalloc

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        bundle = root / "bundle"
        bundle.mkdir()
        source = bundle / "sample.AppImage"
        with source.open("wb") as handle:
            handle.seek(8 * 1024 * 1024 - 1)
            handle.write(b"Z")
        tracemalloc.start()
        try:
            staged = stage(bundle, root / "staged", "x86_64-unknown-linux-gnu")
            _, peak = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        if peak >= source.stat().st_size:
            raise SystemExit("staging allocated the entire installer")
        if sha256_file(source) != sha256_file(staged):
            raise SystemExit("streamed installer content mismatch")
    # A failed replacement must preserve the previous artifact and its digest.
    from unittest.mock import patch

    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        bundle = root / "bundle"
        bundle.mkdir()
        source = bundle / "sample.AppImage"
        source.write_bytes(b"previous installer")
        output = root / "staged"
        target = "x86_64-unknown-linux-gnu"
        staged = stage(bundle, output, target)
        sidecar = staged.with_name(staged.name + ".sha256")
        previous_digest = sidecar.read_bytes()
        previous_paths = set(output.iterdir())
        source.write_bytes(b"replacement installer")

        def partial_copy(src: Path, dst: Path) -> None:
            dst.write_bytes(b"partial")
            raise OSError("synthetic copy failure")

        def fail_digest(path: Path) -> str:
            raise OSError("synthetic digest failure")

        for failure, message in (
            (patch.object(shutil, "copyfile", side_effect=partial_copy), "synthetic copy failure"),
            (patch.dict(globals(), {"sha256_file": fail_digest}), "synthetic digest failure"),
        ):
            with failure:
                try:
                    stage(bundle, output, target)
                except OSError as error:
                    if str(error) != message:
                        raise
                else:
                    raise SystemExit("failed staging unexpectedly succeeded")
            if staged.read_bytes() != b"previous installer" or sidecar.read_bytes() != previous_digest:
                raise SystemExit("failed staging damaged the previous artifact or checksum")
            if set(output.iterdir()) != previous_paths:
                raise SystemExit("failed staging left temporary files")

        if stage(bundle, output, target).read_bytes() != b"replacement installer":
            raise SystemExit("successful restaging did not replace the installer")
        expected = f"{sha256_file(source)}  {staged.name}\n".encode("ascii")
        if sidecar.read_bytes() != expected or set(output.iterdir()) != previous_paths:
            raise SystemExit("successful restaging did not publish a clean checksum")
        if stage(output, output, target) != staged or sidecar.read_bytes() != expected:
            raise SystemExit("same-directory restaging did not preserve the installer")
    print("stage-desktop-artifacts self-test passed")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--search-root", type=Path)
    parser.add_argument("--output-dir", type=Path)
    parser.add_argument("--target")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    if args.search_root is None or args.output_dir is None or args.target is None:
        parser.error("--search-root, --output-dir, and --target are required")
    stage(args.search_root, args.output_dir, args.target)
    return 0


if __name__ == "__main__":
    sys.exit(main())
