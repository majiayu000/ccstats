#!/usr/bin/env python3
"""Print license notices for the npm packages bundled into the desktop frontend.

Reads the runtime (non-dev) packages from package-lock.json and the license
files installed under node_modules. Run after `npm ci`.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import tempfile
from pathlib import Path

LICENSE_FILE = re.compile(r"^(licen[cs]e|copying)([._-].*)?$", re.IGNORECASE)


def runtime_packages(lockfile: Path) -> list[tuple[str, dict]]:
    packages = json.loads(lockfile.read_text(encoding="utf-8"))["packages"]
    return sorted(
        (path, meta)
        for path, meta in packages.items()
        if path and not meta.get("dev") and not meta.get("devOptional")
    )


def license_files(package_dir: Path) -> list[Path]:
    return sorted(
        path
        for path in package_dir.iterdir()
        if path.is_file() and LICENSE_FILE.match(path.name)
    )


def repository_url(manifest: dict) -> str | None:
    repo = manifest.get("repository")
    url = repo.get("url") if isinstance(repo, dict) else repo
    if not url:
        return None
    return url.removeprefix("git+").removesuffix(".git")


def render(project_dir: Path) -> str:
    lines = [
        "## Frontend packages",
        "",
        "JavaScript packages and fonts bundled into the desktop app.",
        "",
    ]
    for path, meta in runtime_packages(project_dir / "package-lock.json"):
        package_dir = project_dir / path
        manifest = json.loads((package_dir / "package.json").read_text(encoding="utf-8"))
        # An npm alias is installed under its alias, but its manifest identifies the package.
        name = manifest.get("name") or path.split("node_modules/")[-1]
        files = license_files(package_dir)
        if not files:
            raise SystemExit(f"no license file found for {name} in {package_dir}")
        lines += [f"### {name} {meta['version']} ({meta.get('license', 'unknown')})", ""]
        url = repository_url(manifest)
        if url:
            lines += [url, ""]
        for file in files:
            text = file.read_text(encoding="utf-8").strip("\n")
            if not text.removeprefix("\ufeff").strip():
                raise SystemExit(f"empty license file for {name}: {file}")
            lines += ["```", text, "```", ""]
    return "\n".join(lines)


def self_test() -> None:
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        lock = {
            "packages": {
                "": {"name": "app"},
                "node_modules/@scope/font": {"version": "1.0.0", "license": "OFL-1.1"},
                "node_modules/dual": {"version": "2.0.0", "license": "Apache-2.0 OR MIT"},
                "node_modules/font-alias": {"name": "@scope/real-font", "version": "1.2.3", "license": "OFL-1.1"},
                "node_modules/tool": {"version": "3.0.0", "dev": True},
            }
        }
        (root / "package-lock.json").write_text(json.dumps(lock), encoding="utf-8")
        font = root / "node_modules/@scope/font"
        font.mkdir(parents=True)
        (font / "package.json").write_text(
            json.dumps({"repository": {"url": "git+https://example.com/font.git"}}),
            encoding="utf-8",
        )
        (font / "LICENSE").write_text("Font license text\n", encoding="utf-8")
        (font / "latin-400.css").write_text("", encoding="utf-8")
        dual = root / "node_modules/dual"
        dual.mkdir(parents=True)
        (dual / "package.json").write_text("{}", encoding="utf-8")
        (dual / "LICENSE_APACHE-2.0").write_text("Apache text", encoding="utf-8")
        (dual / "LICENSE_MIT").write_text("MIT text", encoding="utf-8")

        alias = root / "node_modules/font-alias"
        alias.mkdir(parents=True)
        (alias / "package.json").write_text('{"name":"@scope/real-font"}', encoding="utf-8")
        (alias / "LICENSE").write_text("Aliased font license text", encoding="utf-8")

        output = render(root)
        for expected in (
            "### @scope/font 1.0.0 (OFL-1.1)",
            "https://example.com/font\n",
            "Font license text\n```",
            "### @scope/real-font 1.2.3 (OFL-1.1)",
            "Aliased font license text",
            "### dual 2.0.0 (Apache-2.0 OR MIT)",
            "Apache text",
            "MIT text",
        ):
            if expected not in output:
                raise SystemExit(f"missing {expected!r} in output:\n{output}")
        if "tool" in output or "latin-400" in output:
            raise SystemExit(f"dev package or non-license file leaked:\n{output}")

        # Do not let a second, valid license hide a missing notice in a dual-license package.
        for blank in ("", " \t\n", "\ufeff\n"):
            (dual / "LICENSE_MIT").write_text(blank, encoding="utf-8")
            try:
                render(root)
            except SystemExit as error:
                if str(error) != f"empty license file for dual: {dual / 'LICENSE_MIT'}":
                    raise
            else:
                raise SystemExit("empty license file was included in notices")

        (dual / "LICENSE_MIT").unlink()
        (dual / "LICENSE_APACHE-2.0").unlink()
        try:
            render(root)
        except SystemExit as error:
            if "dual" not in str(error):
                raise
        else:
            raise SystemExit("package without a license file was not rejected")
    print("npm-notices self-test passed")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("project_dir", nargs="?", type=Path)
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return 0
    if args.project_dir is None:
        parser.error("project_dir is required")
    sys.stdout.write(render(args.project_dir))
    return 0


if __name__ == "__main__":
    sys.exit(main())
