#!/usr/bin/env bash
# Stable entry point for the primary eframe browser build.
set -euo pipefail
project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
build_profile="${1:-web-release}"
exec "$project_root/scripts/build-eframe-web.sh" "$build_profile"
