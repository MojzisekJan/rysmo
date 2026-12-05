#!/usr/bin/env python3
"""Hash the checked-in inputs used by the native and WebAssembly eframe builds."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def build_inputs() -> list[Path]:
    paths = {Path("Cargo.toml"), Path("Cargo.lock")}
    for directory in (Path("crates"), Path("vendor"), Path(".cargo")):
        root = ROOT / directory
        if root.exists():
            paths.update(path.relative_to(ROOT) for path in root.rglob("*") if path.is_file())
    paths.update(path.relative_to(ROOT) for path in ROOT.glob("rust-toolchain*") if path.is_file())
    web_build = Path("scripts/build-eframe-web.sh")
    if (ROOT / web_build).is_file():
        paths.add(web_build)
    return sorted(paths, key=lambda path: path.as_posix())


def main() -> None:
    digest = hashlib.sha256()
    paths = build_inputs()
    for path in paths:
        digest.update(path.as_posix().encode("utf-8"))
        digest.update(b"\0")
        digest.update((ROOT / path).read_bytes())
        digest.update(b"\0")
    print(json.dumps({
        "file_count": len(paths),
        "sha256": digest.hexdigest(),
        "algorithm": "SHA-256 over sorted relative paths and file bytes, each separated by NUL bytes",
    }, indent=2))


if __name__ == "__main__":
    main()
