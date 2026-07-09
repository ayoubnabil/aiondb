#!/usr/bin/env python3
"""Check that user-facing version references match the workspace version.

Sources of truth compared:
  - Cargo.toml [workspace.package] version (authoritative)
  - README.md "Status: vX.Y" line

Exits non-zero with a diagnostic when they disagree, so the release
line can never drift silently again (the README announced v0.4 while
the workspace shipped 0.5.0).
"""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def workspace_version() -> str:
    cargo = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    in_workspace_package = False
    for line in cargo.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_workspace_package = stripped == "[workspace.package]"
            continue
        if in_workspace_package:
            match = re.match(r'version\s*=\s*"(\d+\.\d+\.\d+)"', stripped)
            if match:
                return match.group(1)
    raise SystemExit("error: no [workspace.package] version found in Cargo.toml")


def readme_status_version() -> str:
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    match = re.search(r"^Status: v(\d+\.\d+)\b", readme, flags=re.MULTILINE)
    if not match:
        raise SystemExit('error: no "Status: vX.Y" line found in README.md')
    return match.group(1)


def main() -> int:
    version = workspace_version()
    major_minor = ".".join(version.split(".")[:2])
    readme_version = readme_status_version()
    if readme_version != major_minor:
        print(
            f"error: README.md says 'Status: v{readme_version}' but Cargo.toml "
            f"workspace version is {version} (expected 'Status: v{major_minor}')",
            file=sys.stderr,
        )
        return 1
    print(f"version consistency OK: workspace {version}, README v{readme_version}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
