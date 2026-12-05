#!/usr/bin/env python3
"""Compare equal-size renderer viewport captures without resampling."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageChops, ImageStat


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("left", type=Path)
    parser.add_argument("right", type=Path)
    parser.add_argument("--left-backend", default="unspecified")
    parser.add_argument("--right-backend", default="unspecified")
    parser.add_argument("--adapter", default="unspecified")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()

    left_image = Image.open(args.left).convert("RGB")
    right_image = Image.open(args.right).convert("RGB")
    if left_image.size != right_image.size:
        raise SystemExit(f"capture dimensions differ: {left_image.size} != {right_image.size}")

    difference = ImageChops.difference(left_image, right_image)
    pixels = list(difference.getdata())
    pixel_count = len(pixels)
    exact_pixels = sum(pixel == (0, 0, 0) for pixel in pixels)
    within_one = sum(max(pixel) <= 1 for pixel in pixels)
    stats = ImageStat.Stat(difference)
    result = {
        "method": "Pillow RGB per-pixel comparison; no registration, resampling or colour correction",
        "dimensions": list(left_image.size),
        "adapter": args.adapter,
        "renderers": {"left": args.left_backend, "right": args.right_backend},
        "inputs": {
            "left": {"path": str(args.left), "sha256": sha256(args.left)},
            "right": {"path": str(args.right), "sha256": sha256(args.right)},
        },
        "metrics": {
            "pixel_count": pixel_count,
            "mean_absolute_channel_error": round(sum(stats.mean) / 3, 9),
            "max_channel_error": max(max(channel) for channel in difference.getextrema()),
            "identical_pixel_fraction": round(exact_pixels / pixel_count, 9),
            "within_one_level_pixel_fraction": round(within_one / pixel_count, 9),
            "pixels_differing": pixel_count - exact_pixels,
        },
        "limitations": [
            "This compares viewport-only output from one software adapter, not editor UI, interaction, performance or physical-GPU quality.",
            "A small pixel difference can still be visually important; inspect the source captures alongside these aggregate metrics.",
        ],
    }
    rendered = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(rendered)
    print(rendered, end="")


if __name__ == "__main__":
    main()
