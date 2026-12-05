#!/usr/bin/env bash
# Compatibility entry point; all Android builds use the eframe NativeActivity.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exec "$ROOT/scripts/build-android-apk.sh" "${1:-arm64-v8a}"
