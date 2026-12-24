#!/usr/bin/env python3
"""Compare paired native and web eframe screenshots using Pillow only."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

from PIL import Image


REGIONS = {
    "whole": (0, 0, 1280, 800),
    "toolbar": (0, 0, 1280, 94),
    "viewport": (95, 94, 1280, 760),
    "scene_core": (320, 250, 970, 610),
    "status": (0, 760, 1280, 800),
}


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def pixels(image: Image.Image):
    return image.convert("RGB").load()


def region_metrics(native, web, rect: tuple[int, int, int, int]) -> dict[str, float | int]:
    x0, y0, x1, y1 = rect
    count = (x1 - x0) * (y1 - y0)
    absolute_error = 0
    exact = 0
    within_eight = 0
    for y in range(y0, y1):
        for x in range(x0, x1):
            left, right = native[x, y], web[x, y]
            error = tuple(abs(a - b) for a, b in zip(left, right))
            absolute_error += sum(error)
            exact += error == (0, 0, 0)
            within_eight += all(channel <= 8 for channel in error)
    return {
        "pixels": count,
        "mean_absolute_channel_error": round(absolute_error / (count * 3), 6),
        "exact_pixel_fraction": round(exact / count, 6),
        "pixel_fraction_with_all_channels_within_8": round(within_eight / count, 6),
    }


def magenta_mask(pixel) -> bool:
    red, green, blue = pixel
    return red > green * 1.35 and blue > green * 1.25 and red > 60


def surface_overlap(native, web) -> dict[str, float | int | None]:
    x0, y0, x1, y1 = REGIONS["viewport"]
    native_count = web_count = intersection = 0
    for y in range(y0, y1):
        for x in range(x0, x1):
            left, right = magenta_mask(native[x, y]), magenta_mask(web[x, y])
            native_count += left
            web_count += right
            intersection += left and right
    union = native_count + web_count - intersection
    return {
        "native_surface_pixels": native_count,
        "web_surface_pixels": web_count,
        "intersection_pixels": intersection,
        "intersection_over_union": round(intersection / union, 6) if union else None,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native", type=Path)
    parser.add_argument("web", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--native-backend", default="unspecified")
    parser.add_argument("--native-adapter", default="unspecified")
    parser.add_argument("--web-backend", default="unspecified")
    parser.add_argument("--web-adapter", default="unspecified")
    args = parser.parse_args()
    native_image, web_image = Image.open(args.native), Image.open(args.web)
    if native_image.size != web_image.size or native_image.size != (1280, 800):
        raise SystemExit(f"expected matching 1280x800 screenshots, got {native_image.size} and {web_image.size}")
    native, web = pixels(native_image), pixels(web_image)
    result = {
        "method": "Pillow RGB per-pixel comparison; no registration, resampling, or colour correction",
        "dimensions": list(native_image.size),
        "renderers": {
            "native": {"backend": args.native_backend, "adapter": args.native_adapter},
            "web": {"backend": args.web_backend, "adapter": args.web_adapter},
        },
        "inputs": {
            "native": {"path": str(args.native), "sha256": sha256(args.native)},
            "web": {"path": str(args.web), "sha256": sha256(args.web)},
        },
        "regions": {name: region_metrics(native, web, rect) for name, rect in REGIONS.items()},
        "magenta_model_silhouette": {
            "region": "viewport",
            "mask": "R > 1.35*G and B > 1.25*G and R > 60",
            **surface_overlap(native, web),
        },
        "limitations": [
            "The web capture includes a browser performance overlay and restore notification; the native status bar differs, so whole-image error is not a pure renderer comparison.",
            "The scene-core rectangle avoids the diagnostic overlay, but the metric remains sensitive to cursor and inference-tooltip pixels.",
            "The magenta silhouette metric compares thresholded occupancy only; it does not assess shading, text, or input behavior.",
        ],
    }
    native_name = args.native_adapter.lower()
    web_name = args.web_adapter.lower()
    native_model = native_name.split("(", maxsplit=1)[0].strip()
    web_model = web_name.split("(", maxsplit=1)[0].strip()
    if "llvmpipe" in native_name or "software" in native_name:
        result["limitations"].append("The native capture uses a software renderer, so this comparison does not establish physical-GPU quality.")
    elif args.native_adapter != "unspecified" and args.web_adapter != "unspecified" and native_model != web_model:
        result["limitations"].append("The captures use different GPU adapters; pixel differences include adapter-specific output.")
    if args.native_backend != "unspecified" and args.web_backend != "unspecified" and args.native_backend != args.web_backend:
        result["limitations"].append("The captures use different graphics APIs/backends, even when they share the same physical GPU.")
    rendered = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(rendered)
    print(rendered, end="")


if __name__ == "__main__":
    main()
