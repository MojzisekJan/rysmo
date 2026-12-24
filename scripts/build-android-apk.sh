#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SDK_ROOT="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-}}"
if [[ -z "$SDK_ROOT" || ! -d "$SDK_ROOT" ]]; then
    echo "Set ANDROID_SDK_ROOT or ANDROID_HOME to the installed Android SDK." >&2
    exit 2
fi

BUILD_TOOLS_VERSION="${ANDROID_BUILD_TOOLS_VERSION:-}"
if [[ -z "$BUILD_TOOLS_VERSION" ]]; then
    BUILD_TOOLS_VERSION="$(find "$SDK_ROOT/build-tools" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' | sort -V | tail -n 1)"
fi
TOOLS="$SDK_ROOT/build-tools/$BUILD_TOOLS_VERSION"
PLATFORM_VERSION="${ANDROID_PLATFORM_VERSION:-35}"
ANDROID_JAR="$SDK_ROOT/platforms/android-$PLATFORM_VERSION/android.jar"
for tool in aapt2 zipalign apksigner; do
    [[ -x "$TOOLS/$tool" ]] || { echo "Missing Android build tool: $TOOLS/$tool" >&2; exit 2; }
done
[[ -f "$ANDROID_JAR" ]] || { echo "Missing Android platform: $ANDROID_JAR" >&2; exit 2; }
command -v cargo-ndk >/dev/null || { echo "Install cargo-ndk to build the Android native library." >&2; exit 2; }
command -v keytool >/dev/null || { echo "Install a JDK with keytool to sign the debug APK." >&2; exit 2; }
command -v zip >/dev/null || { echo "Install zip to assemble the APK." >&2; exit 2; }

ABI="${1:-arm64-v8a}"
case "$ABI" in
    arm64-v8a) RUST_TARGET="aarch64-linux-android" ;;
    x86_64) RUST_TARGET="x86_64-linux-android" ;;
    *) echo "Usage: $0 [arm64-v8a|x86_64]" >&2; exit 2 ;;
esac

BUILD_DIR="$ROOT/target/android-apk/$ABI"
STAGING_DIR="$BUILD_DIR/staging"
UNSIGNED_APK="$BUILD_DIR/rysmo-unsigned.apk"
ALIGNED_APK="$BUILD_DIR/rysmo-aligned.apk"
APK="$BUILD_DIR/rysmo-$ABI-debug.apk"
LIBRARY="${CARGO_TARGET_DIR:-$ROOT/target}/$RUST_TARGET/release/librysmo_eframe_android.so"
KEYSTORE="$BUILD_DIR/debug.keystore"
mkdir -p "$BUILD_DIR"

ANDROID_HOME="$SDK_ROOT" ANDROID_SDK_ROOT="$SDK_ROOT" \
    cargo ndk -t "$ABI" --platform 26 build --locked --release \
    --package rysmo_eframe_android
[[ -f "$LIBRARY" ]] || { echo "Android native library not found: $LIBRARY" >&2; exit 1; }

"$TOOLS/aapt2" compile --dir "$ROOT/packaging/android/res" -o "$BUILD_DIR/resources.zip"
"$TOOLS/aapt2" link \
    -o "$UNSIGNED_APK" \
    -I "$ANDROID_JAR" \
    --manifest "$ROOT/packaging/android/AndroidManifest.xml" \
    --min-sdk-version 26 \
    --target-sdk-version "$PLATFORM_VERSION" \
    --version-code 1 \
    --version-name 0.1.0 \
    -R "$BUILD_DIR/resources.zip"

rm -rf "$STAGING_DIR"
mkdir -p "$STAGING_DIR/lib/$ABI"
install -m 0644 "$LIBRARY" "$STAGING_DIR/lib/$ABI/librysmo_eframe_android.so"
(cd "$STAGING_DIR" && zip -q -r "$UNSIGNED_APK" lib)
"$TOOLS/zipalign" -f -p 4 "$UNSIGNED_APK" "$ALIGNED_APK"

if [[ ! -f "$KEYSTORE" ]]; then
    keytool -genkeypair -noprompt \
        -keystore "$KEYSTORE" -storepass android -keypass android \
        -alias androiddebugkey -dname "CN=Android Debug,O=Rysmo,C=US" \
        -keyalg RSA -keysize 2048 -validity 10000 >/dev/null 2>&1
fi
"$TOOLS/apksigner" sign \
    --ks "$KEYSTORE" --ks-key-alias androiddebugkey \
    --ks-pass pass:android --key-pass pass:android \
    --out "$APK" "$ALIGNED_APK"
"$TOOLS/apksigner" verify --verbose "$APK"
"$TOOLS/aapt2" dump badging "$APK" | sed -n '1,8p'
sha256sum "$APK"
echo "Built $APK"
