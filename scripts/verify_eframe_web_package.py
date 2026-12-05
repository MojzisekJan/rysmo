#!/usr/bin/env python3
"""Verify the staged eframe web distribution and its ZIP archive."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import zipfile
from pathlib import Path, PurePosixPath


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def local_references(path: Path, text: str) -> set[str]:
    """Return local JS/WASM paths resolved relative to the containing file."""
    candidates = set(
        re.findall(r"(?:src|content)=[\"']((?:\./)?[^\"']+\.(?:js|mjs|wasm))[\"']", text)
    )
    candidates.update(re.findall(r"new URL\(['\"]([^'\"]+\.(?:js|mjs|wasm))['\"]", text))
    candidates.update(re.findall(r"from\s+['\"]([^'\"]+\.(?:js|mjs|wasm))['\"]", text))
    references = set()
    for candidate in candidates:
        if candidate.startswith(("http:", "https:", "data:")):
            continue
        relative = PurePosixPath(candidate.removeprefix("./"))
        if relative.is_absolute() or ".." in relative.parts:
            raise ValueError(f"unsafe local asset reference in {path}: {candidate}")
        references.add(str(PurePosixPath(path.parent.as_posix()) / relative))
    return references


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dist", type=Path, default=Path("target/eframe-web"))
    parser.add_argument("--zip", type=Path, default=Path("target/eframe-web.zip"))
    parser.add_argument("--output", type=Path, help="write the JSON report to this path")
    args = parser.parse_args()
    dist = args.dist.resolve()
    archive_path = args.zip.resolve()
    if not dist.is_dir() or not archive_path.is_file():
        raise SystemExit("The staged distribution directory or ZIP archive is missing.")

    with zipfile.ZipFile(archive_path) as archive:
        corrupt = archive.testzip()
        if corrupt:
            raise SystemExit(f"ZIP CRC validation failed for {corrupt!r}.")
        members = archive.infolist()
        names = [member.filename for member in members]
        if len(names) != len(set(names)):
            raise SystemExit("The ZIP archive contains duplicate member names.")
        for name in names:
            path = PurePosixPath(name)
            if path.is_absolute() or ".." in path.parts:
                raise SystemExit(f"Unsafe ZIP member path: {name!r}.")
            staged = dist.joinpath(*path.parts)
            if not staged.is_file() or archive.read(name) != staged.read_bytes():
                raise SystemExit(f"ZIP member differs from staged file: {name!r}.")

        staged_files = {
            path.relative_to(dist).as_posix()
            for path in dist.rglob("*")
            if path.is_file() and path.relative_to(dist).as_posix() != "build-report.json"
        }
        if set(names) != staged_files:
            missing = sorted(staged_files - set(names))
            extra = sorted(set(names) - staged_files)
            raise SystemExit(f"ZIP membership differs from staging (missing={missing}, extra={extra}).")

        required = {
            "LICENSE",
            "NOTICE.md",
            "RENDERER-ASSETS.md",
            "RENDERER-NOTICE.md",
            "index.html",
            "rysmo_eframe_web.js",
            "rysmo_eframe_web_bg.wasm",
            "web_diagnostics.mjs",
            "worker/worker.mjs",
            "worker/rysmo_worker.js",
            "worker/rysmo_worker_bg.wasm",
        }
        if absent := sorted(required - set(names)):
            raise SystemExit(f"Required runtime or legal files are missing: {absent}.")

        references: set[str] = set()
        for relative in (
            "index.html",
            "web_diagnostics.mjs",
            "rysmo_eframe_web.js",
            "worker/worker.mjs",
            "worker/rysmo_worker.js",
        ):
            references |= local_references(PurePosixPath(relative), archive.read(relative).decode("utf-8"))
        missing_refs = sorted(references - set(names))
        if missing_refs:
            raise SystemExit(f"Runtime code references missing archive files: {missing_refs}.")

        main_wasm = archive.read("rysmo_eframe_web_bg.wasm")
        worker_wasm = archive.read("worker/rysmo_worker_bg.wasm")
        if not main_wasm.startswith(b"\0asm") or not worker_wasm.startswith(b"\0asm"):
            raise SystemExit("A runtime WASM module has an invalid magic header.")
        build_report = json.loads((dist / "build-report.json").read_text())
        if build_report["wasm_sha256"] != sha256(main_wasm):
            raise SystemExit("The staged build report does not match the main WASM module.")
        if build_report["zip_bytes"] != archive_path.stat().st_size:
            raise SystemExit("The staged build report does not match the ZIP size.")

    archive_bytes = archive_path.read_bytes()
    report = {
        "result": "passed",
        "distribution": str(dist),
        "archive": str(archive_path),
        "archive_bytes": len(archive_bytes),
        "archive_sha256": sha256(archive_bytes),
        "archive_members": len(names),
        "staged_members_match_archive": True,
        "zip_integrity_and_paths": "passed",
        "required_license_and_renderer_notices": "present",
        "verified_local_runtime_references": sorted(references),
        "main_wasm_sha256": sha256(main_wasm),
        "worker_wasm_sha256": sha256(worker_wasm),
        "wasm_magic": "passed",
        "browser_startup": "not exercised; requires a local HTTP server",
    }
    encoded = json.dumps(report, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded)
    print(encoded, end="")


if __name__ == "__main__":
    main()
