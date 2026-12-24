#!/usr/bin/env bash
# Replays the GUI workflow scripts in scripts/verify through the release app.
# Each prints its `log` lines; screenshots and saved models land in target/verify.
set -euo pipefail
cd "$(dirname "$0")/.."
app="${CARGO_TARGET_DIR:-target}/release/rysmo"
[ -x "$app" ] || { echo "$app is missing. Run: cargo build --release -p rysmo_eframe --bin rysmo" >&2; exit 2; }
mkdir -p target/verify
failed=0
if [ $# -eq 0 ]; then set -- scripts/verify/*.txt; fi
for script in "$@"; do
    [ -f "$script" ] || script="scripts/verify/$script.txt"
    echo "== $script"
    rm -f target/verify/preferences.json
    RYSMO_PREFERENCES_PATH=target/verify/preferences.json RYSMO_SCREENSHOT=target/verify/unused.png \
        RYSMO_INPUT_SCRIPT="$script" "$app" >target/verify/output.log 2>target/verify/errors.log || {
        echo "$script failed with status $?:" >&2
        tail -n 20 target/verify/errors.log >&2
        failed=1
    }
    grep '^\[' target/verify/output.log || true
done
exit "$failed"
