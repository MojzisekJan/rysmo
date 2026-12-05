# eframe migration

Status: eframe is Rysmo's only application host and release target. The Bevy host,
its optional build path, and the vendored Bevy renderer integrations have been
removed. Work takes place on `codex/eframe-prototype`.
Heron Brush must remain untouched. Do not add CI.

### Current source: native picker suffix fix and paired builds (2026-12-05)

The current source-input fingerprint is
`1dfcac2f917ae261344df28e414c2b9802eb625e452ac6470001017ff96ed682` (468 files).
Native save paths now collapse duplicate trailing filter suffixes returned by
system dialogs, while preserving case and other meaningful filename suffixes.
The focused regressions pass 2/2; app-library Clippy with `-D warnings`, format
and whitespace checks pass. The current optimized WebAssembly passes all 85
serial Chromium scenarios. Current-source native Open cancel, Open selection
and Save As pass through the GTK/Zenity fallback in isolated Xephyr. The active
desktop XDG portal and Windows/macOS dialogs remain open. Previous-source portal
evidence is clearly separated in
`verification/eframe-native-file-picker-screen-reader-source-2026-12-05.json`.
Exact-source unit, web acceptance and build evidence is in
`verification/eframe-native-file-picker-fix-exact-current-2026-12-05.json`,
`verification/eframe-web-acceptance-picker-fix-exact-current-2026-12-05.json`
and the build reports below.

Equivalent locked/offline builds used separate target directories. Linux native
clean/incremental builds took 250.03 / 146.88 s, peaked at 949,804 / 769,112 KiB
RSS and produced the same 44,865,400-byte executable (SHA-256
`429bad7d89d69c304288fa15835925ef2e2e845c2a415075e46f23e66508e5d0`). A second
clean rebuild produced the same native hash. Web release clean/incremental
pipelines, including wasm-bindgen, wasm-opt and ZIP packaging, took 285.62 /
189.48 s and peaked at 3,382,792 / 3,378,336 KiB. Both produced identical
15,227,121-byte optimized WASM (6,359,338 bytes gzip) and 7,972,124-byte ZIP;
the ZIP hashes also match. Package integrity and notice checks pass. Measurements
and logs are in
`verification/eframe-paired-build-picker-fix-exact-current-2026-12-05.json` and
`verification/eframe-web-package-picker-fix-exact-current-2026-12-05.json`.

The renderer/runtime profile remains the immediately preceding source snapshot
(`e259c534…`), because the only subsequent behavior change is native save-path
normalization. Its Radeon 610M native/web and screenshot comparison remains in
`verification/eframe-native-web-runtime-platform-exact-current-2026-12-05.json`
and `verification/eframe-native-web-visual-comparison-platform-exact-current-2026-12-05.json`.

### Previous source snapshot: screen-reader support and paired build refresh (2026-12-05)

The source-input fingerprint for this earlier snapshot was
`e259c53445addf3be6f02b718b23f2ad22e77d604b6f15260014d9a4bab33645` (468 files).
The eframe host enables AccessKit on Windows and macOS, and the browser build
enables egui's web screen-reader integration. File → Settings → Controls has an
opt-in “Speak interface labels while navigating” setting; the stored preference
is applied to egui each frame. A Chromium regression verifies speech requests
when navigating focused interface labels. This confirms browser integration
through a speech API stub, not behavior with a human screen reader. Native
AccessKit runtime and other browser/screen-reader combinations still need
platform checks. Details are in
`verification/eframe-web-acceptance-screen-reader-exact-current-2026-12-05.json`.

On this exact source, the locked/offline Rust suites passed: shared app 244
passed / 3 ignored, eframe host 71 / 2 ignored, renderer 62 / 0 ignored, and
desktop binary 5 / 0 ignored. Clippy with `-D warnings`, formatting and
whitespace checks passed. The report is
`verification/eframe-library-tests-screen-reader-exact-current-2026-12-05.json`.

The Android check exposed five unused desktop startup functions in the Android
stub binary. Their `cfg` gates now exclude Android as well as WebAssembly. This
removes the warnings without changing desktop, iOS or web behavior; the Android
editor continues to enter through its dedicated `rysmo_eframe_android` host.
All six compile checks now pass at the current fingerprint, and the separate
Android activity host check passes too. Windows MSVC still warns that the icon
resource needs a Windows SDK or MinGW `windres` tool. See
`verification/eframe-platform-cross-check-platform-exact-current-2026-12-05.json`.
That exact-source target check also built `rysmo_eframe_android`, then produced
and verified a 13,328,923-byte signed ARM64 debug APK (`cz.rysmo.editor`, API 26
minimum/API 35 target). V2/v3 signature checks and the embedded native-library
hash passed. ADB found no attached device and this SDK installation has no
emulator binary, so install/launch/touch/rendering recovery remain unverified.
In the `e259c534…` source snapshot, the native File menu and Open entry were
visible, and Open launched the GTK portal chooser. An isolated Xephyr replay
canceled Open with Escape, returned to the editor and exited normally. A second replay
selected an existing model through Open and confirmed it loaded. Save As with
both the prefilled name and an edited name wrote a valid model with exactly one
`.rysmo` suffix. Entering a full path into GTK's Ctrl+L location entry instead
produced a repeated suffix; choosing a folder through the normal picker UI still
needs verification. Full details are in
`verification/eframe-native-file-picker-screen-reader-source-2026-12-05.json`.

Paired optimized builds used separate empty target directories and then touched
`editor_host.rs` without changing its contents to trigger recompilation. Native
clean/incremental builds took 383.55 / 150.34 s; both produced the same
44,859,912-byte Linux executable (SHA-256 `0862a4f9…`). Peak RSS was 886,480 /
779,044 KiB. Web release pipelines took 399 / 228 s including wasm-bindgen,
wasm-opt and ZIP packaging; peak RSS was 3,366,148 / 3,336,952 KiB. Both
produced identical 15,226,423-byte optimized WASM (6,359,146 bytes gzip; SHA-256
`c41fa218…`) and reported a 7,971,932-byte ZIP. The current ZIP hash is
`dd0741f3…`; direct clean/incremental ZIP hash comparison was not captured. The
browser package passes its 13-member path, CRC, notice and artifact checks; the
85/85 Chromium run exercised this byte-identical WASM. Full measurements are in
`verification/eframe-paired-build-comparison-platform-exact-current-2026-12-05.json`,
its four linked build logs and
`verification/eframe-web-package-platform-exact-current-2026-12-05.json`.

## Acceptance

A renderer demo is not completion. Existing document workflows, tools, settings,
UI, platform behavior and integrations must work in the eframe host. Reuse model,
tool and application behavior rather than creating a second implementation.
Preserve the current English GUI, branding, layout choices and shortcuts.

Track each milestone with tests and actual native/browser checks. Document
platform checks that require another OS. Eframe must cover the editor workflows
and rendering behavior users already have in Rysmo. Existing recordings from
the previous host can serve as references; no second application host is kept.

## Bevy removal and earlier build comparison (2026-12-05)

Source-input fingerprint for this earlier snapshot:
`f464e37dd7c3b649e5341f46e451cc30186bd837c5d5cd3bd148bc595b1080a8`
(468 build inputs; generate with `python3 scripts/hash-eframe-build-inputs.py`).
The app manifest no longer defines `bevy-host`; `cargo tree --locked --offline`
for the eframe app has no Bevy dependency. Removed the old app host, input,
viewport, face-cache, and renderer modules, along with vendored `bevy_egui` and
`bevy_pbr`. The shared app now builds against eframe contracts.

The paired locked/offline clean/incremental release builds were run on that
source-input fingerprint.
Native clean/incremental builds took 251.98 s / 113.76 s and peaked at
974,644 / 780,996 KiB RSS. The incremental output is a 44,858,208-byte Linux executable (SHA-256
`97def9b0d195f366cf1321aeafc6d2f956a61d42f6a1f029c24859ce3f4f4f9e`). The clean
build succeeded and produced the release executable, but its hash was not saved
before the incremental rebuild, so direct clean/incremental ELF hash equality
is not asserted. The web clean/incremental release pipelines took 349.87 s /
204.55 s and peaked
at 3,382,096 / 3,369,128 KiB RSS. Both produced the same 15,219,154-byte
optimized WASM (6,356,620 bytes gzip; SHA-256
`e48049352d51a62710907d4c2c588a836493363888f36923c26a8e3362cee804`). Both
ZIP builds measured 7,969,280 bytes. The final/incremental ZIP hash is
`f0652197ca2241dbb8e326a569594b61c36b7ae2fcd31fed3b8d3bde91b73e49`; its clean
build hash was not captured separately before overwrite.
Incremental builds were triggered by touching `editor_host.rs` without changing
its content. Commands, input fingerprint, hashes, RSS and logs are in
`verification/eframe-final-source-paired-build-comparison-current-2026-12-05.json`.
The earlier paired run on snapshot `a9124c35…` remains as historical evidence.
That snapshot was rebuilt again after the host cleanup notes and shared UI module
documentation were updated. The native release refresh took
110.38 s at 843,108 KiB RSS; the web release pipeline took 217.83 s at
3,378,872 KiB RSS. They reproduced the 44,858,208-byte native ELF
(`97def9b0…`) and 15,219,154-byte WASM (`e4804935…`). The current 13-member ZIP
is 7,969,280 bytes (`f0652197…`); its changed hash reflects the updated shipped
notices. The exact-source logs are
`verification/eframe-native-final-source-rebuild-2026-12-05.log` and
`verification/eframe-web-final-source-rebuild-2026-12-05.log`. The rebuilt
distribution passes ZIP member, path, CRC and notice validation in
`verification/eframe-final-web-package-current-2026-12-05.json`.

Exact-final-source tests: shared app 243 passed / 3 ignored; eframe host 71
passed / 2 ignored; eframe binary 5/5; standalone renderer 62 passed / 8 manual
GPU tests ignored. The loopback MCP test passed with local bind permission.
`cargo fmt --all -- --check`, `git diff --check` and Clippy with `-D warnings`
pass. Locked/offline eframe checks pass for wasm32, Android ARM64, iOS ARM64,
macOS ARM64, Windows GNU and Windows MSVC. Cross-target checks do not prove
native runtime or packaging. Exact-source test and target reports are linked
below.

The exact final ELF and WASM were profiled on the same AMD Radeon 610M using the
same 72,000-face / 144,000-edge file and 1280×800 output. Native Vulkan recorded
2.110 ms median / 3.466 ms p95 frame interval, 0.523 / 1.003 ms median/p95 CPU
encoding, and 412,212 KiB peak RSS. Chromium 157/ANGLE OpenGL recorded 57.17
editor updates/s (16.8 ms median / 20.7 ms p95 interval), 413,270,016 bytes of
WASM linear memory and 3.72 MB JS heap; browser process RSS is unavailable.
Model open was 557 ms, and the first visible surface was confirmed within 2.15 s
of model installation. Neither runtime had page, console or app exit errors.
These are different host-level cadence and memory measures, not a direct FPS or
RSS ranking. Both 1280×800 captures have 0.999807 model silhouette IoU and
0.021036 scene-core mean absolute channel error. Toolbars match at 99.28% exact
pixels; status bars differ because the browser capture includes profile
diagnostics. Native Vulkan and browser ANGLE/OpenGL remain different backends.
The exact fixture, commands, binary/WASM hashes, raw logs, screenshots and
pixel-comparison limits are in
`verification/eframe-final-source-native-web-runtime-comparison-current-2026-12-05.json`.

A separate headless renderer-only benchmark was rerun from the current source on
Vulkan llvmpipe. A generated 72,000-triangle flat scene at 1280×720 rendered in
57.31 ms median / 59.74 ms p95 including completion wait; CPU command encoding
was 0.403 ms median / 0.479 ms p95, and peak process RSS was 613,084 KiB. The
first cold frame took 30.09 s, consistent with shader compilation on this
software adapter. The test passed and its screenshot shows the renderer output,
not editor chrome. It compares the renderer's direct-depth and forced-prepass
paths (the latter measured 85.98 ms median). This software-only renderer
microbenchmark supplements the exact Radeon native-GUI/browser profile above;
its timings are not directly comparable to that profile. Exact
command, test executable/source hashes, log and image are in
`verification/eframe-current-source-llvmpipe-renderer-72k-2026-12-05.json`.

### Previous-source native/web runtime and visual parity reference (`e259c534…`, 2026-12-05)

The native binary (`0862a4f9…`) and optimized WASM (`c41fa218…`) from source
snapshot `e259c534…` were
profiled with the same 72,000-face / 144,000-edge file, same AMD Radeon 610M and
1280×800 viewport. A 90-point cursor path measured 2.469 ms median / 5.254 ms
p95 native Vulkan frame interval and 0.595 / 1.379 ms median/p95 renderer
encoding; the native process peaked at 411,972 KiB RSS. Chromium 157 on ANGLE
OpenGL recorded 58.65 editor updates/s (16.7 ms median / 20.3 ms p95), 413,270,016
bytes of allocated WASM memory and 4,359,882 bytes of JS heap. Model open was
751.7 ms, and viewport surfaces became visible within 2.48 s after model
installation. Browser process RSS and GPU timing queries were unavailable.

The paired 1280×800 screenshots have 0.021036 scene-core mean absolute channel
error, 0.999807 model silhouette IoU and 99.28% exact toolbar pixels. Whole-image
error is affected by differing browser diagnostics/status UI. Vulkan/RADV and
ANGLE/OpenGL are distinct graphics paths. Native frame pacing and browser editor
update cadence are separate counters; native RSS and allocated WASM memory are
not directly comparable. The 85/85 Chromium acceptance also passed on this exact
WASM hash. Exact inputs, raw profiles, screenshots and comparison are in
`verification/eframe-native-web-runtime-platform-exact-current-2026-12-05.json`
and the files it references.

## Earlier platform acceptance snapshot (2026-12-05)

| Target | Verified here | Still unverified |
| --- | --- | --- |
| Linux desktop | The newer `e259c534…` build completed the current 90-point 72k-face replay on Radeon 610M/Vulkan: 2.469 ms median / 5.254 ms p95 frame interval, 0.595 ms median renderer encoding and 411,972 KiB peak RSS. Older native UI workflow checks cover dialogs, camera, inspector, editing and recovery. | Other GPU vendors and Linux desktop environments remain open. |
| Web | Current WASM `c41fa218…` completed the paired large-scene profile on Radeon 610M/ANGLE with 58.65 editor updates/s, 20.3 ms p95 interval and 413,270,016 allocated WASM bytes. The exact artifact passed 85/85 Chromium scenarios. See the exact-current profile and acceptance reports above. | Browser process RSS and GPU timing queries are unavailable. Firefox and Chromium opened the same saved fixture in targeted checks; Firefox headless SWGL/WebGL warnings mean this is not full Firefox release acceptance. Other browsers and GPU vendors remain open. |
| Android | Current ARM64 build produced a 13,328,923-byte signed APK (`43e38bc1…`); v2/v3 signatures, `cz.rysmo.editor`, API 26 minimum/API 35 target and embedded library hash verified. | No ADB device is attached and the SDK has no emulator; install, launch, picker, touch, rendering and recovery remain unverified. |
| iOS | The current eframe editor binary and `rysmo_mobile` host crate both pass locked ARM64 target checks. `egui-winit` supplies UIKit safe-area insets, which the editor uses through `content_rect`. | App packaging, signing, device launch and visual safe-area/runtime behavior. |
| macOS | Current ARM64 eframe cross-target check passes. | Native build/package/signing, system dialogs and runtime. |
| Windows | The previous GNU GUI build produces a 73,385,594-byte `rysmo.exe` with one icon group/five images and Windows-system/CRT DLL imports. Current GNU and MSVC source checks pass; see the platform check above and `verification/eframe-windows-gnu-exact-source-2026-12-05.json`. | Windows runtime, system dialogs and installer remain unverified. MSVC linking/package signing remain open; its current check warns that no Windows icon resource compiler is available. |

Current-source cross-target checks also pass for Android ARM64, iOS ARM64 (eframe and mobile host), macOS ARM64, Windows GNU x86_64 and Windows MSVC x86_64 on snapshot `a5ea69a728a94823ce3dcc9078a533131c0a5188e3f4bdfa403201237c05722b`. The Android ARM64 target now also builds a signed APK, and the Windows GNU target produces a GUI executable with the current project icon. Cross-target checks prove compilation only; APK signature verification does not prove installation or runtime. The MSVC check reports that no native Windows SDK or MinGW `windres` is available for icon resources. Commands, timings, RSS, logs and limits are in `verification/eframe-platform-cross-check-cavity-current-2026-12-05.json`, `verification/eframe-android-apk-cavity-current-2026-12-05.json` and `verification/eframe-windows-gnu-cavity-current-2026-12-05.json`.

### Current source: contact shadows and screen-space reflections (2026-12-05)

The preceding clean/incremental build comparison used dirty source-input snapshot `d75ea71861fc9d6f2b54946934ab683f0fd74326118e0af52149f77de23795b5` (654 inputs; compute with `python3 scripts/hash-eframe-build-inputs.py`). The shared style stores contact-shadow and screen-space-reflection preferences, defaults both off for older documents, exposes the controls under File → Settings → Appearance, and maps them to the standalone renderer. Contact shadows require shaded faces and sun shadows; reflections require a shaded face mode. Tests on that snapshot passed for model (374, 2 ignored), I/O (144), renderer (60), shared app (241, 3 ignored) and eframe host (71, 2 ignored). Clippy with `-D warnings`, formatting and whitespace checks passed. The full Chromium/ANGLE acceptance passed 84/84; this includes both effects being enabled and surviving save/reopen. The exact commands, hashes, sizes and times are in `verification/eframe-current-renderer-effects-2026-12-05.json`; focused screenshot: `verification/eframe-web-renderer-effects-current-2026-12-05.png`.

The exact snapshot now has clean and incremental release builds for both hosts. Native clean/incremental builds took 244.50 / 170.15 seconds and peaked at 951,168 / 891,048 KiB RSS. Both produced the same 44,871,200-byte Linux executable with SHA-256 `7c55d0cdaa7544c8577fa8bbb6a4cee4894a638b68c60070bc11705c216e262b`. The complete web release pipeline took 325.16 / 209.19 seconds and peaked at 3,378,284 / 3,380,340 KiB RSS. Both produced the same 15,221,216-byte optimized WASM (6,357,429 gzip; SHA-256 `8399b62d5c1564e9ab756134ba5f892d01109da41abe8b669e5a46f361b94cd0`) and the same 7,970,138-byte release ZIP (SHA-256 `63f1be9bfd82bdd0be1fd7b759745468e13f987533f93583ae9008a7351f59da`). Commands and full build logs are referenced in `verification/eframe-current-renderer-effects-2026-12-05.json`.

That exact source and its clean-build outputs were profiled with the same 72,000-face / 144,000-edge fixture, 1280×800 viewport and Radeon 610M. Native Vulkan measured 2.007 ms median / 3.168 ms p95 frame interval, 0.528 / 1.103 ms median/p95 renderer encoding, and 412,784 KiB peak process RSS. Two Chromium/ANGLE WebGL runs measured 57.38 and 57.64 editor updates/s; their median update interval was 17.1 and 16.7 ms, and p95 was 28.2 and 19.9 ms. Both allocated 413,270,016 bytes of WASM linear memory; JS heap was 4.15 and 4.70 MB. Browser process RSS and GPU timing queries were unavailable. Scene-core screenshot error was 0.021036 mean absolute channel value, silhouette IoU 0.999807, and exact toolbar pixel fraction 0.992778. Native frame interval and browser update cadence are separate measures, as are native RSS and browser allocated WASM/JS memory. Details, repeat captures and logs are in `verification/eframe-native-web-runtime-renderer-effects-current-2026-12-05.json` and the files it references.

For source-input snapshot `d75ea71861fc9d6f2b54946934ab683f0fd74326118e0af52149f77de23795b5`, locked/offline cross-target checks passed for Android ARM64, iOS ARM64 (eframe and mobile host), macOS ARM64, Windows GNU x86_64 and Windows MSVC x86_64. The Android ARM64 debug APK also rebuilt and passed v2/v3 signature and embedded-library integrity checks (13,328,923 bytes). MSVC still warned that the Windows SDK or MinGW `windres` needed for the icon resource was unavailable. ADB reported no attached device; iOS, macOS and Windows runtime/package behavior still needs those operating systems/devices. Full logs and the platform/APK report are in `verification/eframe-platform-cross-check-renderer-effects-current-2026-12-05.json`.

The December 5 Windows GNU GUI build from the preceding source snapshot `d1833caf…` was 73,385,183 bytes. The current cavity-enabled Windows GNU GUI binary is 73,380,947 bytes; its PE resources contain the project's five-image icon group. Windows MCP binary packaging remains documented in the prior report. Neither GUI executable has been run on Windows; OS dialogs, MSVC packaging/signing and installer behavior remain unverified. See `verification/eframe-windows-gnu-cavity-current-2026-12-05.json` and `verification/eframe-windows-gnu-lazy-bvh-current-2026-12-05.json`.
The latest paired native/web clean and incremental builds use the cavity-enabled
source snapshot `a5ea69a728a94823ce3dcc9078a533131c0a5188e3f4bdfa403201237c05722b`.
Native clean/incremental builds took 298.17 / 9.74 s and produced a 44,872,352-byte
Linux executable. Web clean/incremental pipelines took 313.47 / 82.75 s including
`wasm-bindgen`, `wasm-opt -Oz` and ZIP packaging (Cargo profile: 234 / 14.59 s); the
7,968,982-byte ZIP contains the 15,219,353-byte optimized WASM. Clean and
native binaries and optimized WASM hashes match between their clean and incremental builds; the web ZIP size also matches. The same 72k-face fixture
was profiled on Radeon 610M: native Vulkan pointer frames measured 2.198 ms median /
3.418 ms p95 with 422,836 KiB peak RSS; browser WebGL2/ANGLE editor updates measured
57.83/s with 20.0 ms p95, 413,270,016-byte WASM memory and 4,336,691-byte JS heap.
Native process RSS and browser linear memory are different measures. Matched captures
on the same GPU report 0.021 mean absolute scene-core channel error and 0.999807
magenta-silhouette IoU, while Vulkan/RADV and OpenGL/ANGLE remain different paths.
The current web binary passed all 84 serial Chromium scenarios (0 failures or
skips), including Cavity shading UI toggle and save/reopen. The matched screenshot
comparison reports 0.021 mean absolute scene-core channel error and 0.999807
silhouette IoU. See `verification/eframe-paired-build-cavity-current-2026-12-05.json`
for commands, RSS, hashes, screenshots and raw build/runtime logs, and
`verification/eframe-web-acceptance-cavity-current-2026-12-05.json` for the exact
acceptance command and result. The preceding lazy-picking build remains in
`verification/eframe-paired-build-lazy-bvh-current-2026-12-05.json`.

The current snapshot also passes the full locked, offline Rust workspace suite:
1,228 tests passed, zero failed, 15 documented manual GPU/benchmark tests ignored,
and all 13 doctest targets passed. The exit code was confirmed as zero on the
incremental verification run. The report and complete output are in
`verification/eframe-workspace-tests-lazy-bvh-current-2026-12-05.json` and `.log`.

The full 84-test browser acceptance for that pre-lazy-picking snapshot passed on physical hardware
WebGL using the Radeon 610M: 84 passed, no failures or skips, in 490.02 s. This
includes the direct renderer quality settings/fallback regression. The exact
result and harness hashes are in
`verification/eframe-web-acceptance-current-hardware-radeon-final-2026-12-05.json`.
The
pre-lazy-picking native/web profiles used the same 72k-face fixture on that adapter, with
native Vulkan/RADV and browser ANGLE/OpenGL. Native measured 2.152 ms median /
3.708 ms p95 frame interval, 0.546 ms median renderer encoding and 412,528 KiB
peak RSS. The browser measured 57.71 editor updates/s, 20.4 ms p95 update interval
and 413 MB allocated WASM memory; browser process RSS was unavailable. The 1280×800
comparison reports 0.999807 model-silhouette IoU and 0.021036 scene-core mean
absolute channel error. Exact commands, artifacts, measurements and caveats are in
`verification/eframe-native-web-runtime-current-radeon-2026-12-05.json` and
`verification/eframe-web-acceptance-current-hardware-radeon-2026-12-05.json`.
Set `RYSMO_WEBGL_BACKEND=angle-gl` to select this local hardware path; the default
remains SwiftShader. No CI was added.

### Exact-current lazy-picking native/web runtime profile (2026-12-05)

The current `d1833caf…` source snapshot was measured on the AMD Radeon 610M
using the same 72,000-face / 144,000-edge fixture and 1280×800 viewport. Native
Vulkan/RADV measured 1.984 ms median / 3.186 ms p95 frame interval and 0.510 /
1.024 ms median/p95 renderer encoding over 90 pointer samples; peak process RSS
was 415,476 KiB. WebGL/ANGLE measured 57.79 editor updates/s, 16.6 ms median /
19.9 ms p95 update interval, 413,270,016 allocated WASM bytes and 4,312,077
bytes of JS heap. Chromium process RSS and GPU timing queries were unavailable.
Native and browser screenshot comparisons report 0.999807 model-silhouette IoU,
0.021036 scene-core mean absolute channel error, and 99.93% of scene-core pixels
within eight channel levels. Native frame pacing and browser editor/RAF cadence
are distinct measures; the same GPU does not make the Vulkan and ANGLE paths
identical. Full commands, hashes, screenshots and caveats are in
`verification/eframe-native-web-runtime-lazy-bvh-current-2026-12-05.json` and
`verification/eframe-native-web-visual-comparison-lazy-bvh-current-2026-12-05.json`.

A focused browser UI regression now exercises the WebGL renderer's Appearance
settings on Radeon 610M: Ambient Occlusion can be enabled, and a document saved
with native MSAA plus AO keeps those choices when opened in WebGL. The UI shows
“MSAA 4x (using TAA)” and explains that MSAA is unavailable while temporal AA
is used where supported. The test passed on 2026-12-05; its captured controls
and fallback state are `verification/eframe-web-renderer-quality-controls-2026-12-05.png`
and `verification/eframe-web-renderer-quality-msaa-fallback-2026-12-05.png`.
It is part of `tests/web/editor.test.mjs` and can be run with the same browser
environment as the acceptance command using `--test-name-pattern='Web renderer exposes advanced image quality'`.
The current native renderer crate also passes all 60 unit tests with
`cargo test --locked --offline -p rysmo_renderer --lib`, including its GL
shader/backend path, post-effect/MSAA fallback rules, temporal-AA history and
GPU upload contracts.
On source snapshot `2cc99afb999bf004711d63df5eb12bde73f62f9478e80b4e53c5bcc5ed4c5cbf`,
the shared editor passes 241 tests with 3 ignored (`cargo test --locked --offline -p rysmo_app --lib`),
the native eframe host passes 71 with 2 manual GPU tests ignored (`cargo test --locked --offline -p rysmo_eframe --lib`),
and the desktop binary passes 5 (`cargo test --locked --offline -p rysmo_eframe --bin rysmo`).
The eframe MCP localhost integration test needs a loopback listener;
the full host suite passed when run with localhost access enabled.
The full locked, offline default-feature workspace run on that same snapshot
also passed: 1,227 tests across 34 targets, no failures, 15 documented manual
GPU/benchmark tests ignored, and all 13 doctest targets clean. It took 611.41 s
with one Cargo job and peaked at 2,567,224 KiB RSS. The reproducible report is
`verification/eframe-workspace-tests-current-2026-12-05.json`; localhost access
was enabled for the authenticated TCP MCP test.
The ignored native eframe viewport capture was also run explicitly against both
Vulkan and GL on the same Lavapipe/llvmpipe software adapter; both captures
passed and produced 1280×720 Material viewports of the shared demo model. A
pixel comparison found 99.8689% identical pixels, mean absolute channel error
0.000438 and maximum channel error 1. This checks backend consistency for one
scene on a software GPU; it does not exercise window chrome, platform dialogs or
physical-GPU quality. Commands, adapter data, hashes and limits are in
`verification/eframe-native-viewport-backend-comparison-llvmpipe-current-2026-12-05.json`;
the Vulkan and GL captures are
`verification/eframe-native-viewport-llvmpipe-current-2026-12-05.png` and
`verification/eframe-native-viewport-llvmpipe-gl-current-2026-12-05.png`.
The exact-source native binary also passed a Settings replay on Xephyr: the
Quality preset switched Lighting to Sun, Edit → Undo Style removed the dirty
marker, and reopening Appearance produced a screenshot byte-identical to the
initial Flat settings. Screenshots, fixture/binary hashes and limits are in
`verification/eframe-native-settings-undo-current-2026-12-05.json`.

The December 4 Radeon 610M native/web screenshot and runtime comparison remains a
historical hardware baseline from source hash
`fbfc312f182d3bfe7196d48270cce0c799fe855c022f39c1b9494fe2ba24de70`; it is not an
exact-current-source performance comparison. That run reported toolbar similarity
of 99.3%, scene-core mean absolute channel error of 0.021 and silhouette IoU of
0.999807. GPU timestamps and browser process RSS were unavailable there.
Historical GPU build comparisons remain available in
`verification/eframe-paired-build-comparison-amdgpu-final-2026-12-04.json`.
The production native and web dependency trees were rechecked with locked offline dependencies against the December 5 snapshot: the native tree has 517 entries and the web tree 405, with no Bevy entries. The legacy reference host is isolated behind the optional `rysmo_app/bevy-host` feature.

### Firefox headless modeling workflow (2026-12-05)

Firefox 159.0 was driven through its built-in Marionette protocol, without a
display server, geckodriver or Playwright Firefox runtime. The staged pre-lazy-picking
WASM (`b672e8e1706d1e2d888149dd23e5a2f4b0fce0baa2570daa9373cc8186defcdf`,
15,218,286 bytes) reached `ready` on the `Gl` backend at 1280×800. The replay
created a metre-based model, drew a 2×1 m Rectangle, pushed it 1 m into a solid,
then checked Undo and Redo. Diagnostics reported 1 face/4 edges/4 triangles for
the rectangle and 6 faces/12 edges/24 triangles for the box. Undo restored the
rectangle and Redo restored the box. Zoom Extents reduced camera distance from
9 to 4.480. A matching Chromium 157 SwiftShader scenario passed 1/1 against the
same WASM and produced the same topology. Visual inspection shows a shaded box
with dark topology edges in both screenshots; this is qualitative evidence, not
pixel parity, because the Chromium capture includes a document tab row that
Firefox's welcome-template path does not.

The earlier blank-face observation came from a mismatched fixture: the Firefox
smoke had created a millimetre model but typed `2,1`, so its face was only
2×1 mm. Switching to the metre template made the geometry comparable and
visible. Firefox still logs SWGL framebuffer-mapping and WebGL depth-texture
filtering warnings; this targeted workflow does not establish physical-GPU
quality or full Firefox editor acceptance. The complete interactive suite
remains Chromium-only.

Reproduce it with `python3 scripts/firefox-web-smoke.py --dist target/eframe-web
--output-dir docs/verification/eframe-firefox-web-smoke-current-2026-12-05`.
The script waits for the app's ready state, clicks the Metres new-model card,
creates the rectangle and solid, checks Undo/Redo and Zoom Extents, then stores
the JSON report, Firefox log, and screenshots. The exact results are in
`verification/eframe-firefox-web-smoke-current-2026-12-05/report.json` and the
screenshots are
`verification/eframe-firefox-web-smoke-current-2026-12-05/firefox-welcome.png`
and `verification/eframe-firefox-web-smoke-current-2026-12-05/firefox-editor.png`;
the pre-Zoom-Extents box capture is
`verification/eframe-firefox-web-smoke-current-2026-12-05/firefox-box.png`.
The Chromium command, screenshot and side-by-side limits are in
`verification/eframe-cross-browser-pushpull-current-2026-12-05.json`.

The VSync preference also passed a current-source native UI replay: the
Application settings page starts unchecked with a clean preference directory,
checking it saves `vsync:true`, and a second process reloads the checked value.
Screenshots and exact input scripts are in
`verification/eframe-native-vsync-settings-current-2026-12-05.json`. This ran
on Xephyr/llvmpipe, so it verifies UI, persistence and host reconfiguration logic,
not physical display presentation.

The native profile exposed a presentation pacing problem on this Radeon
610M/RADV desktop: VSync enabled produced approximately one-second frame
intervals although renderer encoding took about 1 ms. The native editor now
defaults to VSync off and exposes the preference under File → Settings → Startup
& power. A 90-pointer replay on the same 72,000-face model with VSync off now
measures 10.577 ms median / 12.651 ms p95 frame interval, 0.516 ms median
renderer encoding and 415,236 KiB peak RSS. Turning VSync on reproduces the
approximately one-second cadence on this machine. Full trace, screenshot, binary
and fixture hashes are in
`verification/eframe-native-72k-vsync-off-current-2026-12-04.json`; the earlier
VSync-on and presentation-mode investigation remains in
`verification/eframe-native-72k-amdgpu-bloom-pacing-investigation-2026-12-04.json`.
This finding is specific to one physical GPU/display stack.

## Full web acceptance before lazy picking (2026-12-05)

The full-suite browser acceptance before the lazy per-mesh BVH change is recorded in
`verification/eframe-web-acceptance-current-hardware-radeon-final-2026-12-05.json`.
It exercised optimized WASM SHA-256
`b672e8e1706d1e2d888149dd23e5a2f4b0fce0baa2570daa9373cc8186defcdf`
(15,218,286 bytes) and passed 84/84 serial Chromium scenarios in 490.02 s,
with no skipped scenarios or browser errors, on Radeon 610M through ANGLE/OpenGL.
The exact same artifact also passed 82/82 scenarios on SwiftShader, recorded in
`verification/eframe-paired-build-comparison-windows-subsystem-2026-12-05.json`.

### Current web acceptance after lazy picking (2026-12-05)

The current source snapshot is `d1833caf03d8e214416645b367cb3eb15bfa28d3a66aec74248499f16a1e6222`. Its optimized WASM is 15,218,671 bytes, SHA-256
`95cf309df7e637d2f1ade55b7824dca602508aa3dce651bb73c72bd2d9f8fe40`. The 84-scenario serial Chromium suite passed against this exact artifact in 507.36 seconds, with zero failures, skips, page errors or console errors. It covers rectangle PushPull, face selection/Delete/Undo, endpoint inference, rendering settings, import/export, recovery and the editor tools. A separate startup probe on this exact WASM confirmed AMD Radeon 610M through ANGLE/OpenGL (`verification/eframe-webgl-adapter-lazy-bvh-current-2026-12-05.json`). Browser RSS remains unavailable.

The rebuilt 13-member release ZIP is 7,968,517 bytes, SHA-256
`20421dc443e681bf08d820b0423c4f8dbfde40d6f6f9178ca43616d164c9e9ea`; package paths, CRCs, staged/archive equality and required notices passed verification. The full-suite report is `verification/eframe-web-acceptance-lazy-bvh-current-2026-12-05.json`; focused workflow screenshots and details are in `verification/eframe-web-picking-lazy-bvh-current-2026-12-05.json`. Package verification is recorded in `verification/eframe-web-package-lazy-bvh-paired-build-current-2026-12-05.json`. The full suite requested ANGLE GL; a separate startup probe of the same WASM confirmed the renderer string in `verification/eframe-webgl-adapter-lazy-bvh-current-2026-12-05.json`.
That snapshot’s 13-file release ZIP is 7,968,540 bytes with SHA-256
`4dc2d6a4c8bc15cfa4d61f11c3f75b329262b5341c6160aabf1b33f4469e4e5a`; the staged
archive/package verification passed. Clean/incremental native builds took
308.66/0.61 s; web build and packaging took 371.57/73.07 s. Full hashes, sizes,
RSS and command details are in
`verification/eframe-paired-build-comparison-windows-subsystem-2026-12-05.json`.

### Exact-final-source cross-target compilation (2026-12-05)

The exact final build inputs `f464e37d…` pass locked/offline eframe checks for
Android ARM64, iOS ARM64 (both eframe and the mobile host), macOS ARM64, Windows
GNU x86_64 and Windows MSVC x86_64. The individual commands, timings and logs
are recorded in `verification/eframe-platform-cross-check-exact-current-2026-12-05.json`.
These checks establish compilation only; signing, installation, native runtime,
system pickers and GPU rendering still require the corresponding operating
systems or devices.

### Exact-final-source Linux native UI replays (2026-12-05)

The final-source ELF `97def9b0…` has fresh, isolated Xephyr replays for Camera tools (Position Camera, Look Around and Walk), all seven standard views, Pan and Zoom Window, Copy/Paste with Undo/Redo/save, Help, Inspector and Settings. Saved camera documents confirm the view orientations and camera values. Copy/Paste restores 1 face after Undo and 2 after Redo, then saves 8 vertices and 8 edges. Inspector Properties shows the selected 1 m component's volume, size, material and tag. Settings changes the renderer preset, undoes it and scrolls to the lower controls. Exact scripts, logs, screenshots, saved documents and input hash are in `verification/eframe-native-workflows-exact-current-2026-12-05.json` and `verification/eframe-native-ui-exact-current-2026-12-05.json`. These replays use software Vulkan/llvmpipe; platform-specific file pickers remain open.

### Exact-final-source browser acceptance (2026-12-05)

After the final source-input snapshot `f464e37dd7c3b649e5341f46e451cc30186bd837c5d5cd3bd148bc595b1080a8` was rebuilt, all 84 serial Chromium scenarios passed against its exact optimized WASM SHA-256 `e48049352d51a62710907d4c2c588a836493363888f36923c26a8e3362cee804` (442.45 s; 84 passed, zero failed or skipped). This closes the earlier exact-source web-suite gap: the run covers the editor workflows listed by the existing suite, including geometry tools, renderer settings, camera/scenes, touch cancellation, Undo/Redo, document recovery, and import/export. Chromium 157 requested ANGLE GL; the same exact WASM has a separate adapter probe confirming AMD Radeon 610M/OpenGL. The fresh 13-member release ZIP is 7,969,280 bytes (SHA-256 `f0652197ca2241dbb8e326a569594b61c36b7ae2fcd31fed3b8d3bde91b73e49`) and passes package path, integrity, local-reference and notice checks. Reproduce the suite with the command and environment in `verification/eframe-web-acceptance-exact-current-2026-12-05.json`; test screenshots and harness hashes are recorded there. Browser RSS is unavailable; native OS, other browser/GPU, and physical-device validation remain open.
Firefox 159 also passes the current exact WASM startup and modeling smoke: it creates a rectangle, Push/Pull box, checks Undo/Redo, and Zoom Extents at a 1280×800 canvas. The report and captures are in `verification/eframe-firefox-exact-current-2026-12-05/`. Firefox logs repeated WebGL texture-row-stride overhead warnings, so this is functional compatibility evidence, not Firefox performance or release acceptance.

## Milestones

- [x] Extract a standalone renderer with explicit scene/material contracts and provenance.
- [x] Validate the renderer outside the workspace and in native/WebGPU hosts.
- [x] Complete exact-source Chromium acceptance for the editor and its browser workflows. The current 85-scenario run includes geometry tools, renderer settings, camera/scenes, touch cancellation, Undo/Redo, recovery, imports and exports. It passed on the exact optimized WASM recorded in `verification/eframe-web-acceptance-picker-fix-exact-current-2026-12-05.json`.
- [x] Validate native camera, viewport and editing workflows on the exact-source Linux binary. Isolated replays cover all standard views, Position Camera, Look Around, Walk, Pan, Zoom Window, Copy/Paste, Undo/Redo and save; see `verification/eframe-native-workflows-exact-current-2026-12-05.json`.
- [x] Validate native Help, Inspector Model/Properties and Settings on the exact-source Linux binary; see `verification/eframe-native-ui-exact-current-2026-12-05.json`. The full exact-source browser suite also exercises the browser UI surfaces.
- [ ] Complete current-source native Open/Save As acceptance on the active desktop portal, then verify system dialogs on Windows and macOS. Open cancel, Open selection and full-path Save As pass through the Linux Zenity fallback on isolated Xephyr; duplicate-suffix unit tests also pass. Native file-worker and recovery tests pass on source snapshot `f464e37…`: 12 worker tests, 9 recovery tests and 17 file-path/workspace tests. See `verification/eframe-native-file-picker-fix-exact-current-2026-12-05.json`, `verification/eframe-native-file-picker-screen-reader-source-2026-12-05.json` and `verification/eframe-native-file-recovery-exact-current-2026-12-05.json`.
- [x] Validate core native and browser file workflows. Exact-source browser tests cover document tabs, Save As/reopen, dirty guards, recovery, imports and exports; native worker tests cover round trips, concurrent/background-tab saves, cancellation and close/recovery behavior. See the exact-source browser acceptance, native file recovery and library test reports.
- [x] Validate editor input surfaces covered by automated acceptance: native Copy/Paste and Undo/Redo, browser keyboard/touch workflows, context menu, workspace persistence, and canvas accessible naming. The latest exact-source browser acceptance is in `verification/eframe-web-acceptance-picker-fix-exact-current-2026-12-05.json`; native replay evidence is from source snapshot `f464e37…` in `verification/eframe-native-workflows-exact-current-2026-12-05.json`.
- [ ] Complete physical-device input and broader accessibility review, including pen pressure, OS tablet mappings, screen readers and non-Chromium keyboard navigation.
- [x] Verify exact-source compilation for Android ARM64, iOS ARM64, macOS ARM64, Windows GNU x86_64 and Windows MSVC x86_64; build and inspect the signed Android debug APK and Windows GNU GUI executable. The latest source fingerprint and APK checks are in `verification/eframe-platform-cross-check-platform-exact-current-2026-12-05.json`; prior Windows executable evidence is in `verification/eframe-windows-gnu-exact-source-2026-12-05.json`.
- [ ] Verify runtime, native packaging/signing/installers and system integration on physical Android, iOS, macOS and Windows devices. Cross-target compilation and artifact inspection do not establish native runtime parity.
- [x] Validate representative native and web document round trips and editing workflows in eframe.
- [ ] Verify rendering quality and backend compatibility across supported platform/GPU combinations. The paired Radeon 610M native-Vulkan/browser-OpenGL profile and pixel comparison are from source snapshot `e259c534…`, immediately before the native save-path-only suffix fix; renderer code is unchanged across that delta. An exact-current WASM/SwiftShader profile is recorded in `verification/eframe-web-72k-runtime-picker-fix-exact-current-2026-12-05-summary.json`. An exact-current headless standalone native renderer capture now passes on llvmpipe/Vulkan; it validates native rendering without an OS window, not full-app or physical-GPU runtime (see `verification/eframe-native-72k-renderer-picker-fix-exact-current-2026-12-05.json`). A matching exact-current full-window Radeon runtime capture remains unavailable because this host cannot open its X.Org display. Linux interactive screenshots also use llvmpipe/Vulkan; cross-vendor/OS renderer checks remain open.
- [x] Make eframe the only active native and browser application host. The exact normal dependency trees exclude Bevy; reproducible clean/incremental build, size, runtime, memory and visual comparison reports are linked above. No CI was added.

### Studio environment intensity audit (2026-12-04)

An audit confirmed the existing Studio intensity mapping is intentional: the
renderer applies `Environment.intensity` to panorama radiance while generating
the diffuse/specular IBL maps, then applies `ambient_intensity` to the final IBL
contribution. The host therefore sets ambient strength to 1.0 when it supplies
either an imported or built-in Studio panorama. Applying the setting at both
stages would square it. Regression tests cover both panorama paths:
`cargo test --locked --offline -p rysmo_eframe --lib renderer_configuration_tests`.
This verifies the host/shader multiplier contract, not GPU pixel parity; visual
review across the Studio intensity range remains part of rendering acceptance.

### Renderer lint and regression pass (2026-12-04)

The standalone renderer passes `cargo clippy --locked --offline -p
rysmo_renderer --all-targets -- -D warnings`; the app library and all eframe
host/renderer targets also pass Clippy with `-D warnings`. The pass removed 91
redundant borrows from the shared input and UI modules, three now-unneeded `mut`
bindings, a manual record-alignment modulo check, and clarified the renderer's
cached lighting bind groups, profile-edge data and environment cache with named
fields. Overlay segments use fixed-size slice chunks and renderer configuration
uses a named input struct. The app library suite passes 237 tests with 3 ignored.
The eframe host suite passes 70 tests with 2 manual GPU tests ignored when its
loopback-dependent MCP integration test is enabled, and the
renderer passes all 60 tests. Rustfmt and `git diff --check` pass. The exact
commands and current paired artifact hashes are in
`verification/eframe-clippy-cross-target-current-2026-12-04.json`.

### Current shared app, renderer and eframe host tests (2026-12-05)

The exact final build-input snapshot `f464e37d…` passes the portable library
test suites: shared app 243 passed / 3 ignored, eframe host 71 passed / 2
ignored, eframe binary 5/5, and renderer 62/62; the eight manual renderer GPU
image/performance checks remain ignored. The localhost MCP integration test
passes when the test process can bind its local ephemeral port. `cargo fmt`
and `git diff --check` also pass. Exact command, source fingerprint and counts
are in `verification/eframe-library-tests-exact-current-2026-12-05.json`.

### Native eframe host unit tests (2026-12-04)

The current host library test suite contains 72 tests. Running
`cargo test --locked --offline -p rysmo_eframe --lib` in the default sandbox
reports 69 passing tests, 1 MCP listener failure and 2 ignored manual GPU tests;
the listener cannot bind its ephemeral localhost port there (`PermissionDenied`,
`Operation not permitted`). Running the same full suite with permission to open
that local-only socket passes 70 tests, with only the 2 manual GPU tests ignored.
The current native host also passes
`cargo clippy --locked --offline -p rysmo_eframe --all-targets -- -D warnings`,
`cargo fmt --all -- --check` and `git diff --check`.
The 20 adapter tests pass, covering material and axis edge colors, disabled edge
overlays, hidden ghosts, section cuts and wireframe topology. A current native
Xephyr replay now opens File → Settings, scrolls the Appearance panel, resizes
the window, and checks the renderer Quality preset with Ctrl+Z. Its screenshots,
replay scripts and CPU-rendering limitation are in
`verification/eframe-native-settings-ui-final-2026-12-04.json`. Physical-GPU
visual review and OS-specific macOS/Windows dialogs remain unverified.

The shared annotation UI tests pass 4/4 with
`cargo test --locked --offline -p rysmo_app --lib ui::`. They exercise dimension
font measurement and pick bounds, preview label placement without mutating the
dimension layout, multiline text measurement, and text reprojection after camera
movement. They run through egui's headless context and do not replace native
window interaction or visual review.

The current shared application library suite passes 243 tests with 3 ignored
using `cargo test --locked --offline -p rysmo_app --lib`. It runs without the
Bevy dependency and exercises the shared tools, UI, selection,
annotations, clipboard, undo/redo, file workflows and dirty-close handling.
The tool and gesture crate passes all 153 tests using
`cargo test --locked --offline -p rysmo_tools --lib`, including touch gesture
recognition and modelling-tool behavior.
The standalone renderer suite also passes all 62 tests with
`cargo test --locked --offline -p rysmo_renderer --lib`, covering backend
shader variants, texture data packing, camera projection/picking, atmosphere,
lighting, shadows, TAA and section picking.
The shared I/O suite passes 144/144 with
`cargo test --locked --offline -p rysmo_io --lib`. It covers native document
round-trips and validation, OBJ/DXF/GLB import, SKP import/export round-trips,
COLLADA/FBX/KMZ/3DS exports, textured materials, scene hierarchy, and corrupt
or over-budget input handling. This validates the common format implementation
used by the eframe host, not its native export-dialog interaction.
Fresh `cargo tree --locked --offline` checks for `rysmo_eframe`,
`rysmo_eframe_web --target wasm32-unknown-unknown`,
`rysmo_eframe_android --target aarch64-linux-android` and
`rysmo_mobile --target aarch64-apple-ios` contain no Bevy packages. Each active
host resolves the eframe editor and standalone `rysmo_renderer`; no legacy
Bevy host remains in the workspace or production dependency graphs. Exact
commands and results are in
`verification/eframe-host-dependency-audit-2026-12-04.json`.

Current native file lifecycle tests pass 12/12 with
`cargo test --locked --offline -p rysmo_app --lib native_files::tests:: --
--skip benchmark_background_file_dispatch`; native recovery tests pass 9/9 with
`cargo test --locked --offline -p rysmo_app --lib native_recovery::tests::`.
They cover worker save/open, concurrent tab saves, edits during open, dirty-close
rechecks, recovery restoration/discard and close flush. A process-level eframe
stdio MCP smoke also passed with native binary SHA-256
`232b6dadd621ea55fb5a48ee87e9647272d848f9bf9cd2e4f78c4f203206d6cd`: launching
`rysmo --mcp testdata/export-materials.rysmo` and calling `describe_model` returned
2 faces, 8 edges and 2 materials with exit code 0 and no stderr. The TCP MCP
integration remains blocked by the sandbox's localhost bind restriction as noted
above.

### Previous release pair before world-bounds cache (2026-12-04)

The native incremental release build took 125.67 s (828,520 KiB peak RSS) and
produced a 43,947,568-byte Linux executable. The web release pipeline took
205.86 s (3,378,736 KiB peak RSS) and produced a 15,215,639-byte optimized WASM
(6,356,394-byte gzip) and a 7,967,136-byte distribution ZIP. Both artifacts come
from the same current dirty source snapshot. The exact WASM SHA-256
`67118889800eb4e94f4a1cabbed5ac7493e8257566fdc6f6809861648fe9b72e` passed all
73 serial Chromium acceptance scenarios in 389.79 s. Native and WASM all-target
Clippy checks both pass with `-D warnings`.

The current web artifact also rendered the 72,000-face / 144,000-edge fixture at
1280×800 on an AMD Radeon 610M through ANGLE OpenGL. The profile recorded 84,747
model-coloured pixels and 26.34 editor updates/s over its pointer phase, with
57.1 ms median / 83.0 ms p95 editor-update intervals. WASM linear memory was
413,270,016 bytes and JavaScript heap was 4,524,237 bytes after profiling. GPU
timestamps and Chromium process RSS were unavailable. Screenshots are saved as
`verification/eframe-web-72k-clippy-current-2026-12-04.png` and
`verification/eframe-web-72k-clippy-current-final-2026-12-04.png`.

The native binary SHA-256 is `00bd6a0231b61445a53a0899a2ea172d2c77b4597c20cb5651e21e646c5ea60d`.
These are incremental, not clean-build timings; the exact clean-build pair in
`verification/eframe-exact-current-build-comparison-2026-12-04.json` is from the
immediately preceding source snapshot. A same-adapter native runtime profile remains unavailable. The exact-source
Xephyr run uses CPU llvmpipe; a follow-up on display `:0` reached the X server and
Radeon DRM device but timed out before collecting a frame sample. Native/web GPU
frame times and memory figures therefore remain non-equivalent. The exact-source
Xephyr results and limits are in
`verification/eframe-native-web-runtime-material-cache-2026-12-04.json`; build
hashes and browser checks are recorded in
`verification/eframe-clippy-cross-target-current-2026-12-04.json`.

### Large-model render-path bounds cache (2026-12-04)

The eframe render path previously recalculated whole-document bounds while
building every rendered view. `Document::definition_bounds` walks faces, edges,
nested instances, dimensions and annotations and builds temporary vertex sets.
The host now caches this result by document generation and content revision;
selection and camera changes reuse it, while document edits and replacement
invalidate it. Unit tests cover cache reuse, revision invalidation, caching an
empty result, and revealing a hidden edge after enabling “Show hidden geometry”.
The eframe native suite passes 66 tests with two manual GPU tests ignored and
the live MCP test filtered; native and WASM all-target Clippy pass with
`-D warnings`.

An A/B profile used the same staged 72,000-face / 144,000-edge file, Chromium
157, AMD Radeon 610M through Mesa/ANGLE OpenGL, and 1280×800 viewport. The
pre-cache run produced 26.34 editor updates/s (57.1 ms median / 83.0 ms p95).
Two post-cache runs produced 56.01 and 57.77 updates/s; the latest recorded
16.9 ms median / 33.0 ms p95. This is roughly 2.13× the baseline update rate,
with a 60% lower p95. RAF interval p95 was 66.8 ms before and 33.3 ms after.
Every capture had 84,747 model-coloured pixels, matching the rendered result.
The before/after hashes, build cost, full profiles and limitations are in
`verification/eframe-world-bounds-cache-2026-12-04.json`; the current capture is
`verification/eframe-web-72k-bounds-cache-final-2026-12-04.png`. The baseline
has one run and there are two post-change runs, so variance is not fully
characterized.

The optimized WASM SHA-256 `ea875537061c81e7ca3929b23b49cb25c378b42da841236e7dbaa89ba5bbc995`
passes the full serial Chromium suite (73 passed, 0 failed, 406.80 s) on the
preceding source snapshot. Current build and acceptance figures are recorded in
the material-cache section below. The earlier incremental release builds took
115.03 s native (755,592 KiB peak RSS) and
180.05 s web (3,375,668 KiB peak RSS). Fresh separate target directories
produced the same hashes in 326.04 s native (957,456 KiB) and 327.97 s web
(3,375,024 KiB). The native binary is 43,947,248 bytes; the browser WASM is
15,215,512 bytes (6,356,201 gzip) and the distribution ZIP is 7,966,943 bytes.
Native ELF and browser ZIP are different delivery formats, so their sizes are
reported separately. Exact commands, artifacts, profile data and acceptance are
in `verification/eframe-world-bounds-cache-2026-12-04.json` and
`verification/eframe-web-acceptance-bounds-cache-2026-12-04.json`.

### Material glow lookup cache (2026-12-04)

The host caches whether the document has any emissive material by document
generation and content revision, avoiding a material-table scan during each
interactive render. A regression test edits a material's glow and checks the
cache invalidates. The current optimized WASM
`f710c5b6bf9ed2e9e3c2dd0f8a51ed1348dd22aed98f0d1ed070f1f57bf48c6a` passes all
73 serial Chromium acceptance scenarios (73 passed, 0 failed, 504.56 s). The
native eframe library suite passes 67 tests (2 ignored, 1 live MCP test
filtered); native and WASM all-target Clippy pass with `-D warnings`. Current
browser artifact size is 15,215,703 bytes (6,356,407 gzip), with a 7,967,149
byte distribution ZIP. A fresh large-model profile on the current artifact
measured 57.68 editor updates/s (16.6 ms median / 19.7 ms p95), 16.8 ms p95
requestAnimationFrame intervals, 84,747 model-coloured pixels, 413,270,016
allocated WASM bytes and a 4,177,020-byte JavaScript heap. No page or console
errors occurred; the capture was visually reviewed. GPU timing queries were
unavailable, so these are browser scheduling and memory observations, not GPU
frame-time or total process-memory measurements. The profile is recorded in
`verification/eframe-web-runtime-material-cache-2026-12-04.json` with its
`verification/eframe-web-72k-material-cache-current-2026-12-04.png` capture.

For this exact dirty-source snapshot, clean and incremental artifacts match.
The Linux binary is 43,947,576 bytes (SHA-256
`232b6dadd621ea55fb5a48ee87e9647272d848f9bf9cd2e4f78c4f203206d6cd`): clean
build 243.15 s / 962,476 KiB peak RSS; incremental 136.04 s / 754,464 KiB.
The optimized WASM SHA-256 is
`f710c5b6bf9ed2e9e3c2dd0f8a51ed1348dd22aed98f0d1ed070f1f57bf48c6a`: clean
web build 338.35 s / 3,371,164 KiB peak RSS; incremental web pipeline 172 s.
The native binary and browser ZIP are different delivery formats, so sizes
are reported separately. See
`verification/eframe-current-build-material-cache-2026-12-04.json` for exact
commands and input hashes. Build and acceptance records are
`verification/eframe-current-web-build-material-cache-2026-12-04.json` and
`verification/eframe-web-acceptance-material-cache-2026-12-04.json`. Clean
builds used separate target directories; clean and incremental hashes match
for both targets.

### Browser idle repaint scheduling

Browser asynchronous file, texture, import and recovery completions now request
an immediate eframe repaint through the registered `egui::Context`. The editor
uses a one-second periodic tick for browser autosave and persistence polling
while idle; pointer and keyboard input still wake it through egui. A Chromium
regression test observed 3 editor updates over 3.2 seconds after renderer
settling, and a pointer move caused another update within the 750 ms test bound.
That is 0.94 idle UI updates/second versus the previous fixed 10 Hz timer. The
test and exact optimized WASM SHA-256 are in
`verification/eframe-web-idle-repaint-2026-12-03.json`; reproduce with the
browser diagnostic test command in that record. This measures eframe editor
updates, not browser animation callbacks or GPU frame presentation.

The standalone `rysmo_renderer` crate is a high-priority deliverable in its own
right because it is intended for future reuse by Heron Brush. Keep its public
contracts independent of Rysmo's model/UI and Bevy, preserve source provenance,
and validate it as a package. Do not modify Heron Brush as part of this migration.
On 2026-11-29, `cargo tree -p rysmo_renderer --depth 1` showed only bytemuck,
half, web-time and wgpu as normal dependencies. The current source packages as a
66-file, 512.8 KiB compressed archive; Cargo's package verification passes. The
`examples/offscreen.rs` consumer integration uses only the crate's public API. The
freshly extracted archive passes `cargo check --all-targets` outside the workspace,
and its library also checks for `wasm32-unknown-unknown` with both wgpu WebGPU and
WebGL features enabled. Running the extracted archive's example rendered a 640×480
PNG on llvmpipe Vulkan. All 60 renderer unit tests pass, including adapter-backed GL
and GPU texture-table checks. Package and consumer-example evidence is in
`verification/eframe-renderer-package-2026-11-29.json`.
The current eframe host suite passes 58 tests (two manual GPU tests are ignored), including the authenticated localhost MCP integration test; run it with `CARGO_TARGET_DIR=/tmp/rysmo-eframe-native-target
CARGO_BUILD_JOBS=6 cargo test --locked --offline -p rysmo_eframe --lib`. Tests
include eframe secondary-click,
UI-capture, event-order, wheel-unit and touch-pointer suppression. The updated event
adapter also passes `CARGO_TARGET_DIR=target cargo check --locked --offline --target
wasm32-unknown-unknown -p rysmo_eframe_web`.
The shared app suite passes 232 tests with Bevy disabled (3 ignored), using
`CARGO_BUILD_JOBS=6 cargo test --locked --offline -p rysmo_app --lib
--no-default-features`. These cover shared editor, input,
file-service and close-guard behavior; they do not establish every interactive
workflow. Native recovery adds nine focused tests and a Runtime-level autosave,
close-flush and restart-restore test. The eframe web target also compiles. The
full eframe workspace suite passed 1,218 tests with 15 ignored across 34 targets, including
the live MCP integration tests with loopback access. The Bevy-only renderer
benchmark example is gated behind `bevy-host`, keeping the default workspace
test path Bevy-free. The native and web eframe dependency trees also resolve
without Bevy. The exact-current 2026-12-04 workspace run passes 1,218 tests with
15 ignored; all 13 doctest targets pass. Exact command and outcome are in
`verification/eframe-workspace-tests-exact-current-2026-12-04.json`. A previous
parallel run exposed fixed 500 ms wait windows in two recovery worker tests; their
test helpers now wait up to 30 seconds for completion; the host file-worker tests
and full workspace pass after this adjustment. The earlier per-package dependency
audit remains in `verification/eframe-workspace-tests-2026-12-03.json`; native
recovery details are in `verification/eframe-native-recovery-2026-12-03.json`. A
current workspace all-target Clippy check passes with `-D warnings`; it caught and
fixed three test-only default-initializer style warnings. The nine native recovery
tests pass after that cleanup. The native and web eframe dependency trees remain
Bevy-free. Remaining device, hardware-GPU and non-Linux runtime checks are tracked
in the platform acceptance items above.
A standalone flat-scene benchmark on llvmpipe Vulkan rendered 72,000 triangles at
1280×720 with 0.248 ms median CPU encoding/submission and 49.08 ms median blocking
render completion; process RSS was 581,256 KiB. This software-adapter result is a
renderer baseline only: it has no GPU timestamp support and is not comparable to a
Bevy-host frame until the same scene is measured through both applications. See
`verification/eframe-renderer-frame-benchmark-2026-11-29.json`.

### First-frame stall investigation

The same benchmark now records `FrameStats` phase times. On llvmpipe Vulkan, the
first Solid frame took 30.68 s in command recording; target setup took 0.57 ms and
shadow/frame setup 0.12 ms. A second run with an empty scene and no GPU frame timer
still took 28.20 s in command recording, while its warmed frames had a 10.65 ms
median blocking completion and 0.25 ms median CPU encoding. This rules out the
72,000-triangle upload and the optional frame timer as causes. It points to a
first-use synchronous cost in the software graphics backend, but does not identify
which internal driver operation causes it. The result is specific to llvmpipe and
must be compared against a hardware adapter before treating it as an editor startup
regression. The benchmark exposes `RYSMO_RENDERER_EMPTY_SCENE=1` and
`RYSMO_RENDERER_NO_FRAME_TIMING=1` for reproducing the isolation runs.

## Comparison protocol

Use the same source revision, Rust toolchain, hardware, target, optimization,
features and fixtures. Record commands, environment, failures and warm-up policy.
The equivalent Bevy/eframe build comparison has already been recorded below. Do
not repeat Bevy builds or spend more time on cross-host benchmarking; keep new
performance and rendering checks focused on the eframe application and its own
regressions.

Measure native binaries and distributable assets, uncompressed/gzip web payload,
clean builds and incremental builds after both Rust and shader/UI changes. Use
separate target directories for clean builds. Record elapsed time, peak memory
and disk usage. Keep benchmark output outside Git and commit concise results.

Measure launch and first usable frame, large-project open/save, editing latency,
frame time distributions, idle CPU/GPU, resident memory and sustained interaction.
Use representative Rysmo models, camera, resolution and visual settings. Check
geometry, materials, edges, transparency, shadows, selection, text and UI for
correctness. Include browser compatibility, error handling and feature regressions
alongside performance numbers.

## Current evidence

The initial renderer/host checks are in
`verification/eframe-renderer-2026-11-23.json`. That record describes the initial
read-only stage, not the final migration acceptance.

### Historical warm-build host comparison

Both hosts were rebuilt sequentially from the same worktree with separate,
already populated target directories. The native release rebuild took 450.65 s for
Bevy (1.43 GiB maximum command RSS, 182,181,584-byte binary) and 144.66 s for eframe
(658 MiB, 43,586,096-byte binary). Web release rebuilds, including wasm-bindgen,
`wasm-opt -Oz`, worker and packaging, took 524.25 s for Bevy (8.37 GiB maximum RSS)
and 285.30 s for eframe (3.21 GiB). The eframe wasm is 15,197,691 bytes / 6,351,321
gzip bytes; Bevy's is 30,318,283 / 10,828,823. For the runtime download comparison,
Bevy's source archive is excluded: its 22-file runtime ZIP is 12,599,760 bytes,
against eframe's 12-file runtime ZIP at 7,959,609 bytes. These measurements show
build and payload size, not runtime performance. This historical comparison is
not a runtime-performance comparison. Full historical commands are in
`verification/eframe-current-build-comparison-2026-11-29.json`.

### Clean builds from the current source tree

On 2026-11-29, fresh target directories were used for sequential release builds
of both hosts from this same dirty worktree and lockfile. Native eframe built in
291 s (43.64 MB binary, 0.97 GiB peak RSS), while the Bevy reference took 1,503 s
(182.24 MB, 1.48 GiB). The complete web build, including the worker and package,
took 615 s for eframe (15.20 MB WASM, 7.96 MB runtime ZIP, 3.22 GiB peak RSS) and
1,654 s for Bevy (30.33 MB WASM, 12.60 MB runtime-only ZIP, 8.44 GiB peak RSS).
The Bevy deployment ZIP also includes an 11.18 MB source archive, excluded from
the runtime-only ZIP comparison. The current eframe numbers are about 81% faster
and 76% smaller natively, and 63% faster with a 37% smaller browser runtime ZIP.
These are host-specific clean-build diagnostics; runtime frame pacing and visual
quality still need their own evidence. Full commands and sizes are in
`verification/eframe-clean-build-comparison-2026-11-29.json`.

### Controlled exact-source native and web comparison (2026-12-03)

Using separate empty target directories and six jobs, the current eframe native
release build completed in 238.71 s (43,659,368-byte ELF, 969,840 KiB peak command
RSS). The web release build, including wasm-bindgen, wasm-opt and ZIP packaging,
completed in 290.05 s (15,208,305-byte WASM, 7,964,912-byte runtime ZIP,
3,376,508 KiB peak RSS). The exact web hash passed all 15 browser scenarios.
After touching the renderer adapter file without changing its contents, warm
incremental rebuilds took 101.04 s native and 161.41 s web. Full commands, sizes,
hashes and methodology are in
`verification/eframe-current-platform-comparison-2026-12-03.json` under
`current_exact_source_comparison`.

This was superseded on 2026-12-03 with the idle-repaint change included in both
targets. From separate empty target directories, native release built in 274.07
s (43,942,136-byte ELF, 970,208 KiB peak RSS); web release, including
wasm-bindgen, wasm-opt and packaging, built in 367.83 s (15,214,454-byte WASM,
6,355,981-byte gzip, 7,966,636-byte ZIP, 3,377,420 KiB peak RSS). After touching
`state.rs` without changing its contents, incremental rebuilds took 144.44 s
native and 201.54 s web. The same browser artifact passed all 73 Chromium tests.
Its empty-document WASM memory allocation was 17,563,648 bytes. The native
interactive profile was repeated after granting access to the existing X
server. The current native and browser binaries then ran the same 72k-face
fixture and 90-point path on the same AMD Radeon 610M. Native Vulkan measured
43.21 ms median / 60.01 ms p95 pointer-frame intervals and 416,356 KiB peak RSS;
Chromium WebGL2 measured 54.7 ms median / 83.5 ms p95 editor-update intervals,
413,270,016 bytes allocated WASM memory and 4,012,003 bytes JavaScript heap.
The host counters, backends, viewport captures and memory measures differ, so
the values are not a direct frame or memory equivalence. Side-by-side captures
were visually reviewed; native UI is 1920×1080 physical pixels despite the
1280×800 request, while the browser is 1280×800 CSS pixels. Full data and
screenshots are in `verification/eframe-native-web-runtime-current-2026-12-03.json`.
Build results are in `verification/eframe-exact-current-build-comparison-2026-12-03.json`.

### Same-working-tree Bevy and eframe comparison (2026-12-03)

On the same dirty working tree, controlled warm release rebuilds measured 106.55 s native and 181.28 s for eframe web, compared with 499.05 s and 539.90 s for the legacy Bevy hosts. Peak build RSS was 758,368 KiB native / 3,373,892 KiB web for eframe, versus 1,682,648 KiB / 8,794,320 KiB for Bevy. The native executable was 44,015,752 bytes versus 182,202,576 bytes; optimized web WASM was 15,209,731 bytes versus 64,296,352 bytes, and runtime ZIPs were 7,965,554 versus 13,867,088 bytes. These are host-specific warm builds, not clean builds. The eframe web package is smaller partly because its runtime package does not include Bevy's bundled source archive. Exact commands, hashes, runtime samples and limitations are recorded in `verification/eframe-bevy-current-comparison-2026-12-03.json`.

The shared demo's construction guide was routed alongside depth-tested hidden-edge dashes. A second issue in the overlay shader multiplied reverse-Z depth by 1.005: in orthographic views this pushed nearby lines beyond the near clip plane; clamping to that plane then made hidden edges visible through faces. The shader now applies a bounded relative bias in perspective views and computes a half-pixel world-space bias for orthographic views from the projection's depth slope. A manual GPU regression confirms that guides remain visible through faces while hidden dashed geometry stays occluded, in Material and Wireframe modes on llvmpipe OpenGL and Vulkan. The renderer unit suite passes 60 tests; the eframe native host suite passes 58 tests (two manual GPU tests ignored), and the shared app suite passes 231 tests (three ignored). The latest optimized web artifact is 15,212,918 bytes (6,355,631-byte gzip; ZIP 7,966,248 bytes; SHA-256 `fcd6a60540857623032d3299b7c7ed3f4581c48007994611de26e39f812d787e`). Its exact hash passed all 70 Chromium acceptance scenarios, most recently in 334.48 seconds, including context-menu Save As, document recovery, editable 3D Text and the previously timing-sensitive undo/redo workflows. The renderer visuals were inspected on the current camera-ray build; this same WASM hash passed the complete functional acceptance suite. Artifact measurements and exact browser commands are in `verification/eframe-web-acceptance-2026-12-03.json` and `verification/eframe-current-platform-comparison-2026-12-03.json`; renderer regression details are in `verification/eframe-bevy-current-comparison-2026-12-03.json`.

### Headless runtime diagnostic

The historical 72,000-triangle Solid renderer comparison measured 64.72 ms median
render-and-wait on llvmpipe Vulkan; its setup accidentally left temporal AA enabled,
so it was not testing the direct-depth path that its assertion described. The
benchmark fixture now explicitly disables temporal AA and MSAA. A corrected
release-profile rerun on the same software adapter produced pixel-identical output
for direct forward depth and a forced G-buffer pass. Across 21 interleaved samples,
median render-and-wait was 181.97 ms direct versus 293.26 ms with the G-buffer, and
median CPU encoding was 0.39 ms direct. Process RSS was 560,464 KiB. No GPU timestamp
was available, so render-and-wait includes blocking driver work and cannot predict
hardware performance. First-frame completion was 76.22 s while CPU command recording
was 0.52 ms, illustrating substantial software-driver cache variance. The test
correction and full data are in
`verification/eframe-renderer-frame-benchmark-2026-11-29.json` under
`corrected_direct_depth_benchmark_2026_12_03`.

### Same-fixture native and browser runtime profile (2026-12-03)

The same 72,000-face fixture (SHA-256 `500117f7a242d17166c147eab7647bf6d35176188e84545509e42726ee5da20d`) and 90-point cursor path were measured on the AMD Radeon 610M. Both runs requested a 1280×800 viewport, but the native screenshot is 1920×1080 physical pixels and its actual logical content rectangle was not captured. Native eframe used Vulkan/RADV; headless Chromium used WebGL2 through ANGLE OpenGL. Native pointer frames measured 38.48 ms median / 50.53 ms p95. The browser recorded 17.54 editor updates/s, with 55.8 ms median / 61.6 ms p95 event intervals. This run indicates faster native input-frame pacing, while the different host counters and presentation paths prevent treating it as a definitive performance parity claim.

Native process peak RSS was 406,612 KiB. The browser allocated 413,073,408 bytes of WASM linear memory and used about 4.09 MB of JavaScript heap; Chromium process RSS was unavailable. These memory measurements are not directly comparable. Both screenshots show the same large pink surface, axes and editor chrome; the browser viewport is 1280×800 CSS pixels, while the actual native logical extent is unknown. This is a visual sanity check rather than pixel-equivalence evidence. The native desktop was locked during capture. Full commands, the reusable 90-point input script, samples and limits are in `verification/eframe-native-web-runtime-comparison-2026-12-03.json` and `verification/eframe-native-72k-pointer-profile-2026-12-03.txt`; captures are `verification/eframe-native-72k-pointer-profile-2026-12-03.png` and `verification/eframe-web-72k-pointer-profile-2026-12-03.png`.

At that earlier replay-harness revision, the native-only input module supported `pause N` wall-clock pacing and `sample X Y LABEL` frame logging. Its wasm exclusion left that build hash unchanged. The later camera-start parity patch changed the shared eframe host and produced a refreshed web release; current artifact sizes and hashes are recorded below in `verification/eframe-current-platform-comparison-2026-12-03.json`.

### Interactive native GPU workflow

An actual desktop replay now ran on AMD Radeon 610M through Vulkan. It activated
Rectangle, created one face/four edges/four vertices, undid and redid the edit,
saved through Ctrl+S, confirmed the clean state and closed normally. Six workflow
milestone frames measured 16.585 ms median / 16.704 ms p95 frame intervals, 0.841 ms
median / 2.931 ms p95 renderer encoding and 121,924 KiB peak process RSS over a
4.95-second run. The fixture contains only one rectangle; these sparse milestone
samples are a real-GPU smoke, not a sustained frame-rate, complex-model or broad
memory benchmark. The complete trace and screenshot are in
`verification/eframe-native-workflow-2026-11-29.json` and
`verification/eframe-native-workflow-2026-11-29.png`.

The eframe host's 48 unit tests passed, and native plus wasm target checks passed;
see `verification/eframe-host-target-check-2026-11-29.json`. The open items below
track workflow and rendering parity in the definitive eframe host.

### Large-project recovery cache

On 2026-11-29, a 52,173,261-byte textured/instanced project exposed excess
`String` capacity preventing recovery-cache admission: serialized text measured
57,934,759 bytes but had 89,538,192 bytes of capacity, above the 64 MiB cache
budget. `SavedText` now supports compaction, and recovery compacts only when the
text length fits the budget but its allocation does not. The measured retained
allocation is now exactly 57,934,759 bytes. Repeated unchanged-workspace recovery
fell from 587.50 ms median to 0.00279 ms; camera-only recovery fell from 166.63 ms
to 44.93 ms median. Cold snapshot generation remains about 166.53 ms. These are
native shared-app CPU measurements, not GUI frame-time or Bevy-versus-eframe
comparisons. Full details and commands are in
`verification/eframe-native-large-model-2026-11-29.json`.

A later sandboxed rerun executed 53 host tests successfully, with one failure in the
authenticated MCP test because opening its ephemeral localhost TCP listener returned
`PermissionDenied`; two manual GPU tests remained ignored. The same test passed in
the recorded run above, which had local socket access. This sandbox-only failure is
not counted as an editor regression. See
`verification/eframe-native-tests-2026-12-03.json` for the successful run and its
environment.

## Shared host checkpoint

The eframe entry point now runs the same `EditorApp`, menus, tool shelf and panels
as the Bevy host. The host-independent runtime polls native file jobs or browser
persistence. Close decisions are revalidated after asynchronous work. The old
reduced prototype host and its duplicate file/input controls have been removed.
A native screenshot with a textured model verified the shared chrome and viewport.
The browser bundle includes the existing conversion worker. A Chromium workflow
opened a textured model through that worker, drew a rectangle, undid it and redid
it without JavaScript errors. The shared application suite passed 212 tests with
Bevy disabled; the Bevy host also passed a compilation check. See
`verification/eframe-shared-editor-2026-11-23.json`.

This is implementation progress, not parity acceptance. The eframe host now maps
saved panoramas and the Bevy host's Neutral/Warm studio lighting into the renderer's
environment pipeline, and exposes ambient occlusion and temporal antialiasing on
WebGPU. Immutable environment settings now compare by cached content fingerprint,
avoiding a full pixel scan during per-frame view-state checks. Renderer parity still
needs screenshot comparisons across lighting, tone mapping, shadows, sections and
material styles. A double conversion of vertex material colors was
removed and the llvmpipe renderer check passes, but a fresh app screenshot could
not be captured because this session has no accessible X display. File, annotation,
clipboard and advanced tool workflows still need eframe acceptance checks. The
eframe command-line loader no longer imposes a separate 64 MiB file cap; large-model
load latency and memory still need measurement. Final equivalent-build acceptance
remains deferred until these checks cover the full editor; preliminary native and
web build-size and compile-time measurements are recorded separately.

The shared touch gesture recognizer is now wired into eframe: drag navigation,
pinch/pan, long press and multi-finger undo/redo go through the shared application
handlers. `rysmo_eframe_android` builds a NativeActivity `cdylib`; its exported
`android_main` symbol is confirmed in the linked arm64 shared object, and it passes
the activity's private data directory to Rysmo for preferences and device documents.
Host gesture and app-private preference tests pass. Eframe now detects the first raw
touch before drawing that frame's UI, so the initial interaction uses the touch
layout rather than switching one frame late; regression tests cover this transition
and leave the mouse layout unchanged. The normal Android build script now targets
the eframe NativeActivity instead of the retired Bevy Android entry. Current ARM64
and x86_64 APKs both build, align and verify with v2/v3 signatures; the iOS launcher
cross-check also passes on Linux. The SDK adb command is available, but reports no attached devices; no emulator
package or system image is installed. I rebuilt the current dirty-source arm64 APK
(13,296,155 bytes, v2/v3 signatures verified) after excluding desktop recovery-only
helpers from mobile targets; the iOS cross-check still passes. Install and device
launch remain unverified. Commands, checksums and target limits are in
`verification/eframe-mobile-platform-2026-12-03.json`. The Linux iOS cross-check exposed and
fixed a missing `objc2-foundation/NSEnumerator` feature in the iOS dependency set.
The current source also passes the Windows GNU x86_64 check. All four target checks
were rerun on 2026-11-29; commands and limitations are recorded in
`verification/eframe-host-target-check-2026-11-29.json`. These are type/compile
checks from Linux, not target linking, package creation or device/window tests.
Those steps require Apple tooling, a Windows environment and physical devices.

The eframe host now loads the same persisted editor preferences on desktop,
Android and in the browser. It applies remembered panel visibility, Inspector tab,
touch layout and desktop recent files before the first frame, and uses Android's
app-private preferences directory when provided. The `Sleep renderer when idle`
setting also controls continuous repainting and temporal refinement in eframe.
This closes a host initialization gap; preference persistence still needs platform
runtime checks.

The WebGL2 path is implemented and passes headless Chromium/SwiftShader workflow
checks. Cross-driver browser validation remains open. Eframe's wasm dependency enables wgpu's
WebGL2 fallback. The renderer now has a GL shader path with packed object, material,
probe, light, cluster and light-index records in one `Rgba32Uint` texture, replacing
all shader-visible storage buffers. A 2D-array cube fallback replaces cube-array
sampling. Local probe maps use that fallback too; forward and sky passes use separate
bind layouts so panorama display and probe sampling each remain within WebGL2's 16
sampled-texture limit. Depth reads use comparison sampling and
GL-friendly float render targets. WebGL contact shadows read a separate cached depth
prepass, avoiding an attachment feedback conflict. Only the Safari WebGPU path uses a
copied depth image.
X-ray resolve composites over the background without depending on copied empty
depth values.

Evidence so far uses Linux llvmpipe OpenGL 4.5, with the device requested under
wgpu's `downlevel_webgl2_defaults()`. Renderer construction passes and the manual
multi-mode scene render passes with packed geometry/material tables, a point light
and point-light shadows. This verifies the storage-free shader layouts, the 16
sampled-texture limit, packed GPU table reads, one local reflection probe and the
cube-shadow 2D-array fallback on one desktop GL driver. Headless Chromium with
SwiftShader starts the built web app under WebGL2 without GL validation errors; a
later interactive check loaded an eight-triangle fixture, drew a rectangle, selected
a face, and verified undo/redo. After the separate contact-shadow prepass change, the
new web-dev build again initialized and rendered in Chromium. These checks do not
cover hardware-specific format extensions or other GL drivers. Broader browser
validation across real GPU drivers remains open.

The packed table implementation retains CPU snapshots between updates and uploads
only when table generations change. The [wgpu WebGL2 defaults](https://github.com/gfx-rs/wgpu/blob/trunk/wgpu-types/src/limits.rs)
and [GL adapter capability detection](https://github.com/gfx-rs/wgpu/blob/trunk/wgpu-hal/src/gles/adapter.rs)
remain the reference for the browser path.

Build-comparison capacity snapshot (2026-11-23): the workspace `target` tree is
91 GB, including 5.4 GB in the Bevy `wasm32-unknown-unknown/web-release` directory;
the filesystem had 4.8 GB free. An isolated clean eframe release build cannot be
measured safely alongside these artifacts in the available space. Existing local
preview numbers are not an equivalent production comparison.

Browser automation currently waits for canvas focus before sending editor shortcuts.
An immediate click followed by Ctrl+O timed out intermittently; include fast focus
and shortcut transitions in input acceptance rather than treating the delayed
workflow as proof of every input timing.

The scene adapter now renders both face sides, including independent back-side
paint and the editor's default back-face colour. It also matches the shared editor's
hidden-geometry toggle, including low-opacity hidden faces and dashed muted
soft/hidden edges, and preserves colour transparency when an alpha cutoff is also
set. Wireframe omits fill triangles and draws only the real mesh edges, avoiding
triangulation diagonals. Adapter and host tests and the WebAssembly host check pass.
Visual checks for this scene conversion change remain outstanding.

The `Shaded` face style now selects PBR rendering when Sun or Studio lighting is
active, matching Bevy's style/light interaction; flat lighting keeps the lightweight
solid mode. A regression test covers this style matrix. Glowing paint now maps to the
renderer emissive channel and creates area-weighted point lights with Bevy's flux,
reach and daylight shadow policy; a regression test checks the surface and light.
Material conversion now follows Bevy's face-style rules: Shaded keeps paint and PBR
maps but not the diffuse texture, while X-Ray and Hidden Line omit painted materials;
X-Ray uses the configured face opacity. Regression tests cover Shaded and X-Ray.
After preserving per-face opacity in the Hidden Line shader, the manual native GPU
suite passed on llvmpipe Vulkan in 72.63 seconds. It exercises Material, Solid,
Wireframe, Hidden Line, X-Ray and Monochrome in perspective and parallel views; this
does not replace visual comparison against the Bevy host.

The eframe host now diffs converted scenes before syncing them to the retained
renderer: unchanged material collections and lights are kept, removed object keys
are removed individually, and only new or changed triangle buffers are uploaded.
Material changes still refresh every affected object because triangle material slots
can change. A recording-sink regression suite checks no-op updates, per-object geometry
changes, paint changes, removals and the absence of whole-scene clears. The adapter
still rebuilds per-occurrence scene data on each document content revision, but now
retains unchanged effective meshes and smooth normals by copy-on-write definition
identity. Definitions whose effective mesh depends on a glued cut-opening component
are recalculated because their parent geometry can change when the child changes. A
regression test changes the root definition and confirms the untouched component
source is reused. Per-occurrence transforms, section clipping, material conversion
and overlay generation still run, so large-model editing latency remains to be
measured.

The host also reuses its edge-overlay vector capacity between viewport renders rather
than cloning the complete topology-edge list into a fresh allocation each time. The
scene-sync regression suite passes all 21 eframe library tests, and the eframe library
checks for native targets and `wasm32-unknown-unknown`. These checks do not establish
equivalent runtime performance or browser backend parity.

Native eframe enables the renderer's mip-chain bloom for lit scenes containing
glowing materials, matching the Bevy host's `Bloom::NATURAL` trigger and 0.15
intensity. Flat-lit scenes keep bloom off. The initial WebAssembly host also kept
bloom disabled because the legacy Bevy browser host stopped presenting frames with
its WebGL2 bloom path. The current eframe host uses the standalone renderer's own
WebGL-compatible postprocess instead; its browser verification is recorded below.
This uses the custom renderer’s energy-add composite and is a functional match, not
a pixel-identical bloom implementation.

The eframe viewport now applies the saved render-scale setting to its target resolution,
clamped to the same 0.5–1.5 range as Bevy and under the host's texture-size and pixel
budget limits. A regression test covers downscale, native scale, upscale and limiting.
Display texture decoding now honors the model's texture-size setting, the same
4096 px Web / 8192 px native platform cap as Bevy, and the actual adapter's maximum
texture dimension. It resizes only renderer-owned copies; document images are
preserved. A regression test checks this separation. Material sampling now applies the
project's 1×–16× anisotropy setting; changing it recreates the sampler and requeues
resident material textures so they bind to the new sampler. This invalidates only
texture residency and material table entries; it leaves retained geometry buffers
untouched.

Construction guides are now included in the eframe viewport for every visible
occurrence, with the Bevy context colors, hidden-guide visibility rules, selected-guide
highlight, extended guide lines and point crosses. Adapter and overlay tests cover
guide conversion, visibility and selection tint.

Section-cut and section-plane lines now have their own overlay stream and honor the project's
section width in physical pixels. The renderer expands those lines to screen-space
quads, clips them against the camera near plane and keeps depth testing enabled; other
topology edges and guides remain one pixel wide. The manual llvmpipe Vulkan render test
passes and verifies that a nine-pixel section line covers over three times as many
pixels as a one-pixel line. The eframe host uses the same section-width setting.

Selected section-plane glyphs and selected construction guides now use the same
selection colour as the Bevy viewport. Plane glyph metadata remains separate from
cut-intersection and hatch lines so selection updates do not rebuild the document
scene. Active tool preview lines (including dashed inferences), highlighted edges,
component bounds and clipped translucent face highlights are now included in
eframe's viewport. A separate retained overlay object is updated without rebuilding
the document scene. Changes to the preview invalidate the retained frame even when
the document itself did not change. Scene conversion now tracks the active edit
context, fades geometry outside it, and renders out-of-context profiles with the same
muted colour as the surrounding edges, matching the Bevy viewport. By-axis edge
colours now follow the source mesh axes and use Bevy's classification threshold.
Silhouette profiles now retain the configured
edge colour (including by-axis and by-material modes) instead of always using black.
The renderer now uses the Bevy widths for topology (1.6 px), faded edges (1.2 px),
profiles (3.4 px), selected geometry (3 px), guides (1.2 px), previews (2.4 px),
dashes (1.6 px) and axes (1.4 px), all scaled with the viewport's physical render
resolution just as the section-line width is. The Edges toggle now still controls
Hidden Line mode, while Wireframe always draws the mesh edges as Bevy does. Section
intersection lines are generated independently of filled face conversion, so they
remain visible in Wireframe and continue to clip against all active planes.
The eframe crate passes its host and adapter tests, native all-target checks and a
`wasm32-unknown-unknown` library check. The renderer now has a WebGL2-compatible
shader/layout path: storage records are read from a packed integer texture, cube
arrays use a 2D-array fallback, and GL depth reads use comparison sampling. The
manual llvmpipe test under WebGL2 downlevel limits renders the supported material
modes and point-light shadows on both GL and Vulkan. A second GL render in the same
test uploads and samples a local reflection probe. Actual browser format-extension
coverage and cross-driver visual acceptance remain open; do not claim browser backend
parity until these gates pass.
The browser check exposed and fixed three concrete GL issues: independent blend
states on the transparent pipeline, ANGLE's unsupported `reverseBits` translation,
and wgpu-hal's cube-array classification for arrays with a multiple-of-six layer
count. WebGL now allocates padded 2D arrays and samples scene depth without a GL copy.
Forward contact shadows use a second cached depth prepass so WebGL can read depth
without sampling the forward pass's active attachment. The manual GL render asserts
that the pass draws geometry and that an unchanged view reuses it; the equivalent
Vulkan test also passes. This restores the contact-shadow feature in the GL renderer,
but browser SwiftShader image comparison and hardware-driver review remain open.
See `verification/eframe-contact-shadows-gl-2026-11-24.json` for commands and results.
The built web-dev bundle reaches `ready` in Chromium with SwiftShader WebGL; the
Codex in-app browser restored `export-materials.rysmo` and reported 8 triangles over
9 frames. Chromium reports no WebGPU adapter and falls back to WebGL2. A later
interactive check created a rectangle in that restored model (8 to 12 triangles),
then Ctrl+Z returned it to 8 and Ctrl+Y restored 12; a final undo left the fixture
clean. Selecting a face in the same model showed the blue highlight and `1 selected`
without marking the document dirty. This verifies basic drawing, selection and
undo/redo on the WebGL fallback. File > Save's download fallback and File > Open
Recent restored an edited four-triangle document. On 2026-11-29, an isolated
headless Chromium 157 run also opened `testdata/export-materials.rysmo` through the
HTML file input, captured the exact 1,662-byte Blob produced by File > Save As,
wrote it into the runner-visible filesystem and reopened that exact file; the
editor reported 8 triangles before and after. The repeatable CDP helper is
`scripts/verify_eframe_web_files.py` and requires Python `websockets`,
the local web-dev server, and Chromium started with remote debugging. It disables
the File System Access API in the test page to exercise the fallback only. The real
permission picker and write-in-place path remain unverified. Broader tools, hardware
GPU drivers and contact-shadow visual validation remain open. Full command and result are in
`verification/eframe-web-workflow-2026-11-29.json`.
On 2026-12-02, the repository Playwright suite passed all fourteen web scenarios
against the exact optimized eframe release WASM recorded in
`verification/eframe-web-acceptance-2026-12-02.json`: startup/save, rectangle
draw/undo/redo/save/reopen, persisted camera orbit and zoom, clipboard duplication,
dirty-document guards, OBJ import to a new document and into the current model,
OBJ/MTL round-trip, GLB structure, SVG/PDF and multi-sheet exports, IndexedDB
recovery, and live browser diagnostics with profile download. The tests use
SwiftShader WebGL2 and do not verify File System Access API. The final clean release
build took 548 seconds: 15,200,936-byte Wasm (6,352,484 gzip), 22,053,970 bytes of
runtime assets (7,961,735 gzip), and a 7,963,101-byte ZIP. Its SHA-256 is
`18eee462961e7c8c9b66e834c02f14421cc845d740be3dbebe3e1cb576da44f4`. The same hash
was exercised by the 14-scenario suite. The import preview was shortened so the
dialog's actions are reachable after scrolling on an 800-pixel viewport.

A browser runtime profile with 1,200 instances and 7,200 faces completed on Chromium
157 / AMD Radeon 610M through ANGLE OpenGL 4.6. First visible geometry appeared
1,298 ms after model installation. After editing, the WASM allocation capacity was
98.9 MiB and JavaScript heap was 3.6 MiB. Pointer interaction produced 30.9 editor
updates/s with 51.3 ms p95 intervals; the browser animation-frame p95 interval was
50 ms. The measured editing cadence was 13.8 edits/s (262.1 ms p95 interval), and
four Move edits plus undo depth 4 were verified. GPU timer queries were unavailable;
Chromium RSS could not be collected because Flatpak PID namespace inspection returned
zero. See the acceptance JSON for method and limitations. The profile does not
establish native performance or broad hardware-driver coverage.

A separate clean native Linux release build on the same dirty source revision took
243.40 seconds, peaked at 981,540 KiB RSS and produced a 43,647,704-byte x86_64 ELF.
The corresponding clean optimized web release took 548 seconds. To measure a warm
incremental rebuild, the modification time of `crates/rysmo_app/src/state.rs` was
advanced without changing its contents. Rebuilding the affected native app and
relinking took 153.57 seconds (745,748 KiB peak RSS); rebuilding and packaging the
web release took 320.69 seconds (3,373,100 KiB peak RSS). The web output retained the
same accepted WASM SHA-256. These are forced shared-crate rebuild timings, not
measurements from an actual behavior-changing patch. Full commands and method are in
`verification/eframe-current-platform-comparison-2026-12-03.json`. The warm and
clean native artifacts have the same size, but their ELF build IDs differ, so their
whole-file hashes are distinct. Native GUI launch
could not be verified in the current sandbox because it has no usable X/Wayland
display or `/dev/dri`; an earlier interactive X.Org workflow is recorded below.
The web archive and build metadata can be reproduced with `scripts/build-eframe-web.sh
web-release`. Exact native command, build sizes and runtime evidence are in
`verification/eframe-web-acceptance-2026-12-02.json` and
`verification/eframe-current-platform-comparison-2026-12-03.json`.

### Textured material browser workflow (2026-12-03)

A focused Chromium follow-up now loads a PNG through the browser file picker,
checks that the editor creates an in-model textured material, paints a face,
verifies the saved face references that material, and confirms Undo clears the
assignment. It passed on the current optimized eframe WASM artifact in 4.42
seconds. This focused scenario was added after the 62-test full-suite run, so
the full-suite count and timing above do not include it. Texture pin transforms,
cancel/commit, reset, undo grouping, and save behavior have separate shared-app
unit coverage in `crates/rysmo_app/src/texture_view.rs`. See
`verification/eframe-web-acceptance-2026-12-03.json`.

A native X.Org replay now selects the same textured face, opens the Position
Texture tool through command search and captures its live editing UI on the AMD
Radeon 610M / Vulkan backend. The screenshot shows the selected face, four
editable pins, transform grid and tool controls. The replay exits without saving,
so the source fixture remains unchanged. Its command sequence, binary hash,
runtime state and screenshot are recorded in
`verification/eframe-native-texture-position-2026-12-03.*`. This closes the
native UI capture gap for this tool. A second native replay drags the face,
serializes the resulting four perspective UV pins, then uses Undo and confirms
the pins are cleared while the painted material remains. The initial and edited
screenshots, deterministic source fixture, replay script and saved model are
recorded alongside the workflow report. Reopening the serialized edit in the
native release preserves the changed texture projection. Native Save As dialog
and background file-worker behavior remain separate open checks.

The native eframe host replays the shared workflow-script commands as egui events
(`move`, click/drag, wheel, touch/swipe, keyboard, text, screenshot and exit).
Its explicit `open PATH` and `save PATH` replay actions now call the eframe
application's native asynchronous file-worker API, so replays validate document
state updates and worker completion rather than writing a snapshot directly.
They supply a path in place of the system picker and do not verify its portal UI.
The host-level integration test now uses those same public path APIs and passes
with `cargo test --locked --offline -p rysmo_app
host::tests::native_host_runtime_completes_open_and_save_jobs`; it verifies one
loaded edge, a second saved edge, the active file paths and the clean savepoint.
An interactive X.Org run confirms text shortcut delivery, Rectangle activation,
typed dimensions, creation of one face/four edges/four vertices, Ctrl+Z, Ctrl+Y,
save and clean exit. A second native replay added a 1 m Push/Pull extrusion and
verified Undo returns to the rectangle and Redo restores the closed six-face solid;
Ctrl+S cleared the dirty flag and the app exited normally. Its screenshot, replay
and structured result are recorded in
`verification/eframe-native-pushpull-2026-12-03.png`,
`verification/eframe-native-pushpull-2026-12-03.txt` and
`verification/eframe-native-pushpull-2026-12-03.json`. The original Rectangle
workflow screenshot and exact replay remain recorded in
`verification/eframe-native-workflow-2026-11-29.json` and
`verification/eframe-native-workflow-2026-11-29.png`. This covers a core native
workflow, not all tools, dialogs or file-picker interactions.

The shared scene-recall integration test checks camera and drawing-style restore,
undo and redo. A fresh no-default-features test run passes 218 shared-app tests,
54 eframe host tests passed in the latest native suite (two manual tests ignored),
and all 60 renderer tests. The sandbox does not permit the live TCP MCP listener.

The eframe host now converts egui wheel events to the line units consumed by the
shared camera controls. Point events use 40 logical points per line, and page events
use the current viewport height rather than a fixed zoom amount. The focused wheel
conversion test passes, as do `cargo check -p rysmo_eframe --tests`, rustfmt and
`git diff --check`.

The Bevy and eframe hosts now share their startup decision and demo-model generator.
With default preferences and no file, both show the same Welcome page; a supplied
file opens directly, and `RYSMO_DEMO=1` (native) or `?demo` (browser) starts the same
sample model without Welcome. The shared app suite passes 213 tests with 3 ignored,
the eframe host suite passes all 37 tests, eframe WebAssembly checks, and the Bevy
WebAssembly host checks. A side-by-side browser startup inspection exposed and
verified this parity fix. The native Bevy check reported only existing dependency
warnings; native GUI replay still needs a display server.

The optimized eframe WebAssembly package was rebuilt after this change: 15,186,248
bytes of Wasm (6,347,274 gzip), with 22,033,363 bytes of runtime assets (7,954,292
gzip). Chromium starts it and renders the `?demo` sample with the sample selection.
The regular URL restored the browser's saved workspace, which correctly takes
precedence over Welcome. The Bevy release package was also rebuilt from the same
source tree and revision. Its older checked-in-worktree preview is not used for a
pixel-level comparison; same-revision rendering still needs a controlled screenshot
run.

On 2026-11-24, the web-dev bundle was rebuilt after the shared UI and first-touch
layout changes and opened in Chromium using the local preview server. The app
initialized the eframe canvas and rendered the editor chrome, toolbar, viewport and
status bar. This was a startup/render smoke check only; it did not exercise editing
workflows. The bundle measured 32,319,810 bytes (9,456,169 gzip), with a 12 second
incremental build. These development-profile measurements are not a release-size
comparison. The active-tool name in the status bar is now plain text; tool help stays
available from Help and F1, without an extra persistent explanation affordance.

Remaining eframe acceptance work is tracked in the checklist near the end of this
document. The current source has paired Linux/web build and runtime measurements,
an 85-scenario Chromium acceptance run, and an ARM64 Android package build. The
unresolved work is native picker acceptance on the exact source, runtime and
packaging checks on physical Android/iOS/macOS/Windows targets, accessibility and
input-device review, and rendering validation across additional drivers. Older
build measurements remain historical context in
`verification/eframe-build-comparison-2026-11-24.json`.

On 2026-11-29 both web release hosts were rebuilt from the same dirty source tree
and revision, then opened in the Codex in-app browser at 1280×720 with the same
`?demo` scene. The camera framing, selected object, visible geometry and
editor chrome align. The comparison exposed duplicate front/back face rendering in
eframe; back-face culling is now enabled for scene, prepass and shadow mesh passes,
with fullscreen passes left uncullled. The focused renderer test passes and the
captured image shows the face-color flip resolved. The Solid-only sRGB shading
adjustment was then loaded in the Codex in-app browser at 1280×720; the served Wasm
SHA-256 matched the release build and the runtime reported no console errors or
warnings. Camera framing, model geometry, selection and editor chrome align closely
with Bevy. The eframe background remains lighter and its red face looks slightly
brighter. That comparison exposed that Bevy construction guides are dashed while
eframe had drawn them solid. Eframe now routes guide lines and point connectors
through the dashed overlay, keeps point crosses solid, clips segments at the camera
near plane, and appends hidden-geometry dashes instead of replacing them. Its 46
host tests pass (one manual GPU capture ignored). The guide now appears dashed in the
current browser release. Rectangle drawing, Ctrl+Z and Ctrl+Shift+Z were exercised
in that exact bundle: the sample changed from 608 to 612 triangles, Undo returned
to 608, Redo to 612, and a final Undo restored 608. The screenshot was inspected
live but not saved as a repository artifact. Native parity is still unverified
because this session has no desktop display or GPU device. Build sizes and explicit limits are recorded in
`docs/verification/eframe-visual-parity-audit-2026-11-29.json`.

The renderer calibration first found a host setting mismatch: eframe passed the input
sky colour as its zenith, while Bevy passes the darker zenith from the shared sky
gradient. Both hosts now use the same horizon and zenith values. A second mismatch
was in colour-space order. Bevy interpolates the painted gradient in sRGB before its
sRGB cubemap decodes the texels; eframe had interpolated the linear endpoints. The
renderer now converts those endpoints back to sRGB, interpolates and applies haze
there, then decodes the result to linear light. A GPU readback test compares an
untonemapped sky sample with the Bevy curve: expected RGB [150, 178, 228], actual
[149, 178, 228]. It passes on llvmpipe Vulkan and OpenGL 4.5. A rebuilt web-dev bundle
(13 s incremental, 32,364,532 Wasm bytes) loaded in Chromium, and the background
looked closer to the saved Bevy capture. This historical calibration is retained as
implementation context; renderer correctness is evaluated against Rysmo requirements.
The prior web-release measurements in this audit predate the sRGB interpolation fix. Details are in
`docs/verification/eframe-visual-parity-audit-2026-11-29.json` and
`docs/verification/eframe-web-current-2026-11-29.json`.

The paired web release measurements were 30,318,283 bytes Wasm (10,828,822 gzip)
and 23,722,623 bytes for the Bevy runtime ZIP, versus 15,199,295 bytes Wasm
(6,351,764 gzip) and 7,960,052 bytes for the eframe runtime ZIP. The eframe Wasm
is about half the Bevy Wasm size and its runtime ZIP about one third. The latest
eframe build script reports 200 seconds; the Bevy wrapper reports 212 seconds.
Peak RSS was not captured for this exact pair, so use the separate, earlier
incremental-build comparison for memory figures. These warm shared-workspace times
are indicative, not clean-build benchmarks.

The eframe host now retains CPU buffers for selection, preview, guide, axis,
section, dashed and profile overlays instead of rebuilding their `Vec` allocations
on each renderer update. Face-highlight geometry is cached by document generation,
content revision, edit context, selection and preview inputs. The input adapter also
reuses its pointer-event buffer. Focused tests verify stable overlay geometry,
retained buffer capacity and cache invalidation. This is a source-level allocation
reduction; frame-time and allocation-count improvements have not yet been measured.
`cargo test --locked --offline -p rysmo_eframe --lib` passed all 39 host tests
after these changes.

The unchanged-scene hot path no longer clones the active edit-context `Vec` on every
renderer update. It compares the cached context against the editor slice and copies
the context only when document generation, content revision or edit context changes.
A regression test covers all three cache-key components; the host suite now passes
48 tests with two manual checks ignored (GPU capture and microbenchmark). The isolated
optimized-test microbenchmark measured 21.76–23.29 ns for the old context-clone check
at depths 1–4 and 2.68–3.99 ns for the slice check, saving about 19 ns per view
check. At 60 checks per second that is roughly 1.1 microseconds of CPU time per
second: a real allocation reduction but not a perceptible editor-speed improvement.
This is a microbenchmark, not an end-to-end frame-time result. Reproduction and all
depth measurements are in
`docs/verification/eframe-scene-version-benchmark-2026-11-29.json`.
The updated web-release build was loaded from a fresh origin at 1280×720 and rendered
the same demo successfully; its server log confirmed the Wasm request. Visual brightness
differences remain, and the screenshot is not archived.

Native eframe now has a 4x MSAA forward path. It resolves HDR color and reflectivity
into the normal single-sample post-processing targets. Ambient occlusion and temporal
accumulation retain the Bevy host's FXAA/TAA fallback instead, and browser builds keep
MSAA unavailable. The ignored llvmpipe renderer check now exercises an MSAA frame on
both Vulkan and GL, and compares material-mode output against single-sample output to
confirm that edge coverage changes. Renderer fallback tests, the 37 eframe host tests,
213 shared app tests (3 ignored), native renderer checks and the wasm target check
pass after this change.

The eframe renderer now precomputes a compact, renderer-lifetime Earth-atmosphere
multiple-scattering LUT the first time atmospheric sky is enabled, then uses it in
both sky capture and IBL generation. Its direction-averaged second-order energy
recovery is checked for finite values and variation by sun angle and altitude. The
atmospheric material-mode GPU path passes on llvmpipe Vulkan and GL. The renderer now
has multiple-scattering support, but the LUT still uses the renderer's simplified
integration and analytic direct-sun transmittance, so numeric and pixel parity with
Bevy remains open. Its medium now uses Bevy 0.20's default Earth coefficients and
normalized density profiles: Rayleigh, aerosol scattering/absorption and ozone,
within a 60 km atmosphere. Unit tests check the profile against Bevy's values at
ground level, one scale height and the atmosphere top. The atmospheric GPU path passes
on llvmpipe Vulkan and GL, and the wasm host check passes after these changes. Hardware
GPU and live browser/desktop capture remain open. Normal startup does not pay the LUT
generation cost.

The same revision's `web-dev` bundle also builds successfully: 32,363,174 Wasm bytes
(9,463,185 gzip), or 39,691,388 runtime-asset bytes (11,357,210 gzip), in 50s
incrementally from an isolated target directory. The browser smoke check could not run in this
session: the sandbox denied binding the local preview server port. The WebAssembly
target check passes, but this does not establish browser runtime behavior for the
new atmosphere LUT.

The retained renderer now refreshes packed GL scene tables only when their source
generations change. The focused multi-mode llvmpipe render passes on both Vulkan and
GL, including a local probe on GL. `cargo check -p rysmo_eframe_web --target
wasm32-unknown-unknown` and the `web-dev` bundle build pass; the generated wasm is
32.3 MB (9.46 MB gzip). The next acceptance work is exercising selection,
save/reopen and broader editing workflows in browser WebGL2, then comparing the
same fixtures with the Bevy host.

The authenticated `--mcp-port PORT` / `RYSMO_MCP_PORT` live server now uses one
host-independent request service. Bevy retains its schedule wrapper; native eframe
starts the same loop on its editor thread and exposes the same Window > MCP server
dialog. The MCP save-order test passes both with Bevy disabled and enabled, the
eframe host suite passes, and the Bevy application checks. The eframe CLI now also
preserves the Bevy host's `--mcp [model.rysmo]` headless stdio mode. Both use the
same `rysmo_app::host::run_mcp_stdio` loader and service. A real eframe process
started with `--mcp testdata/export-materials.rysmo` returned the fixture's 2 faces,
8 edges and 2 materials to a `describe_model` MCP request. Its argument parser
skips `--mcp-port` and its value when locating an optional project path. The eframe
runtime's actual localhost TCP listener now also passes an integration test: a
missing token is rejected, authenticated `draw_rectangle` changes the active
document, `describe_model` reads its geometry, and `undo` restores the empty model.
Browser and mobile hosts intentionally do not start the TCP server; they still need
separate integration routes if remote MCP is required there. Evidence is in
`verification/eframe-live-mcp-runtime-2026-12-02.json` and the existing target report
at `verification/eframe-host-target-check-2026-11-29.json`.

The native eframe window now defaults to the Bevy host's 1280×800 size and supports
the same screenshot-only `RYSMO_WINDOW_SIZE` and `RYSMO_COMPACT_PREVIEW` rules.
`RYSMO_SCREENSHOT` is accepted as an alias for `RYSMO_EFRAME_SCREENSHOT`. Unit
tests cover size parsing and the Bevy-compatible defaults; a fresh paired native
screenshot still requires an available display.

The native close path also matches the shared Bevy guard: eframe cancels the first
OS close request while the unsaved-changes dialog is active, then both hosts call
`unsaved::request` and `unsaved::ready_to_close` and flush preferences before exit.
The shared `host::tests::edits_after_a_clean_close_decision_reopen_the_guard` passes
with Bevy disabled. A real X.Org window-close replay displayed the dialog, confirmed
that Escape cancels closing while preserving dirty state, then saved with Ctrl+S and
closed normally. A second X.Org replay on the current native binary confirmed that
Enter in the close dialog chooses Save: the resulting file contains one face, four
edges and four vertices, and the window closes normally. The shared UI test also
clicks Discard with egui pointer events and verifies that the document remains dirty
while the close decision is accepted. Physical mouse activation of Save and Don't
Save, plus window-manager delivery on other platforms, remain open; see
`verification/eframe-native-close-guard-2026-12-03.json`.

The native eframe `Runtime::tick` now has a host-level Open/Save integration test:
it pumps the background file worker to completion, checks the opened model and path,
then edits, saves and reloads the serialized document. The shared suite passes 214
tests with 3 ignored; the eframe suite passes 37 library and 2 CLI tests. This closes
a host wiring coverage gap but does not replace an interactive file-picker test.
Details: `docs/verification/eframe-file-host-2026-11-24.json`.

Photo Matching in eframe now composites the rendered model over its calibration
image. The renderer can preserve alpha through direct resolve, temporal accumulation,
lens effects, FXAA and wireframe output; the host suppresses sky, fog, ground and
panorama display while Photo Matching is active but keeps environment lighting for
the model. The focused output-coverage test passes on llvmpipe Vulkan and GL for
material and wireframe modes. This verifies renderer composition, not interactive
calibration against the Bevy host; a GUI comparison remains outstanding. See
`docs/verification/eframe-photo-alpha-2026-11-24.json`.

The first `web-dev` check recorded after photo transparency rebuilt a 32,364,649-byte
Wasm. The latest rebuild used the complete current dirty source tree, took 340 seconds
including code generation and packaging, and produced a 32,364,276-byte Wasm with
SHA-256 `91013e7b3e99fc717466123f02066af5708cbe822ff7e1785242538ecedc173a`. Its
freshly served `/?demo` page rendered the editor chrome and demo model in Chromium at
1280×720. File > Open reached the expected chooser prompt, but the in-app browser did
not expose a chooser event, so this exact Wasm build's Open/Save round trip remains
unverified. The screenshot was visually inspected but not archived; console output
was not queried. File fallback evidence from an earlier bundle remains in the
separate headless Chromium round-trip below. Current build and browser details are in
`docs/verification/eframe-web-current-2026-11-29.json`.

The preliminary comparison was enabled by removing only Rysmo's generated
`target/debug` and `target/llvm-cov-target` caches; no source files or Heron Brush
files were removed. The two isolated comparison target directories remain under
`/tmp` and can be deleted after their measurements are no longer needed.

The current staged `web-release` build was then served on loopback and opened in
the Codex in-app browser. The empty route started with zero triangles; `/?demo`
loaded and rendered the shared 608-triangle demo at a 1280×720 browser viewport
(1920×1080 canvas). This verifies current browser startup and rendering, but not
editing workflows, Bevy visual parity, deployment, or browser performance. The
run is recorded in `verification/eframe-web-runtime-2026-11-29.json`.

### Historical web editing smoke checks (2026-11-29)

The current optimized web release acceptance and size are recorded in the
2026-12-02 section above. The following entries are historical development-bundle
smoke checks and should not be read as the latest web artifact.

On 2026-11-29, `CARGO_TARGET_DIR=target scripts/build-eframe-web.sh web-dev`
rebuilt the current dirty source tree in 46 seconds. The staged wasm is 32,362,577
bytes (9,463,098 gzip); runtime assets total 39,690,791 bytes (11,357,124 gzip),
and the ZIP is 11,358,394 bytes. The build report records SHA-256
`12eba9ccd79137e4e5010e3e764bcb9c2b84e84582d3965b3cf02c44ec3a95979`.

The current production bundle started in the Codex in-app Chromium at 1280×720,
rendered the demo, activated Rectangle, and passed a visible Ctrl+Z/Ctrl+Shift+Z
undo/redo check. The browser automation interface cannot expose a native file
chooser or download event; the separate headless Chromium fallback round-trip on
the 2026-11-29 bundle is recorded in
`verification/eframe-web-workflow-2026-11-29.json`.

After making `scripts/build-web.sh` forward to eframe, a fresh `web-dev` build from
the current dirty tree completed on 2026-11-29: 32,364,532-byte WebAssembly module,
9,464,481-byte gzip, and 11,359,758-byte ZIP. Its SHA-256 is
`2beefd802736241b23377ced494b264187363e1cec656775bc4659f7a958ea3e`. The local
Chromium fallback workflow opened the fixture and emitted a completed Save As
download event, but its reported path was not visible to the runner, so the exact
new bundle's reopen step remains unverified. A retry then timed out talking to the
already-running Chromium target. Earlier round-trip evidence remains valid for the
November 29 production bundle; this new web-dev build check proves compilation and
packaging only.


### Renderer crate and first-frame checks (2026-11-29)

The extracted `rysmo_renderer` crate now avoids selecting the prepass or forward/blended material pipelines when no visible draws use those phases. A visible-phase mask keeps the checks aligned with opaque, masked, blended and refractive draw batches. AO fullscreen work and the GL contact-shadow depth prepass are also skipped when the scene has no visible opaque or masked draws. Renderer unit tests pass (60 tests), the manual multi-mode GPU workflow passes on llvmpipe Vulkan and OpenGL 4.5, and `cargo check` passes for the native, Android and web eframe hosts. The GL workflow explicitly confirms that visible geometry still runs the contact-shadow prepass.

A software-renderer experiment recorded a lower empty-scene first-frame CPU command-recording time after skipping unused pipelines (36.85 s before and 26.94 s after in the first comparison). A later empty-scene run measured 35.60 s for the first frame and 9.88 ms median for warm render-and-wait, versus 26.94 s on the earlier comparison run. This benchmark disables AO and contact shadows, so it does not measure the latest guards for those passes. The full-scene first frame and subsequent timings were highly variable, and llvmpipe does not expose GPU timestamps. Treat this as a targeted no-op-work reduction, not a performance claim. Hardware measurements remain open. See `docs/verification/eframe-renderer-frame-benchmark-2026-11-29.json`.

The current unlit Solid renderer also has a direct-depth path for eligible scenes: when no prepass-dependent effect is active and outlines are disabled, it skips the G-buffer prepass and writes depth in the forward pass. On llvmpipe Vulkan, an interleaved 72,000-triangle comparison measured 65.97 ms median render-and-wait with direct depth versus 103.51 ms with the prepass forced. The benchmark now reads back both outputs in-process and asserts exact RGBA equality, zero direct-path prepass draws and one forced-path draw; all assertions pass. A standalone headless Bevy 0.20 run on the same adapter rendered the same minimal scene at 35.11 ms median. These measurements are software-renderer diagnostics, not a general renderer ranking or a substitute for testing a physical GPU. The scene excludes the editor UI, textures, and most effects. See the paired experiment details and commands in `docs/verification/eframe-renderer-frame-benchmark-2026-11-29.json` and the standalone host at `crates/rysmo_app/examples/bevy_renderer_benchmark.rs`.

### Parallel shared-editor test run (2026-11-29)

The default parallel run initially timed out in seven shared-editor file-worker tests and one texture-save test. Those tests share a process-wide serialized file worker, so concurrent operations can queue behind one another; their test-only completion deadlines are now 30 seconds instead of 10. Re-running the full `rysmo_app` and `rysmo_eframe` suites with the normal parallel test runner passes: 217 app tests and 48 eframe tests, with 5 manual tests ignored. A separate serial app run also passed (216 tests, 3 ignored). This only changes test wait bounds; worker behavior is unchanged.

Historical note (2026-11-29): at that point the eframe host suite passed 48
tests with 2 manual tests ignored, and the optional Bevy reference executable
was still present. That executable and host feature have since been removed.
The primary executable is `rysmo_eframe --bin rysmo`; the web builder is
`scripts/build-eframe-web.sh`.

### Current native test run (2026-12-02)

The shared application suite passes 218 tests with Bevy disabled (3 ignored), the eframe host suite passes 48 tests (2 manual GPU tests ignored), and all 60 renderer tests pass. Camera history also has a regression test for distinct-view deduplication and reverse-order restoration. The combined run filters only the live TCP MCP integration test. Running that MCP test unfiltered in this sandbox fails before the listener starts because binding an ephemeral localhost port returns `PermissionDenied`; its protocol assertions are therefore not revalidated here. The exact commands, counts and sandbox limitation are recorded in `verification/eframe-native-tests-2026-12-02.json`.


### Eframe cavity shading control (2026-12-05)
The current native release binary is 44,872,352 bytes (SHA-256 bfc34b7dd1cf8691651822ea0cf691debc7352f14502c7eacd4c85b1beb9209a); its cached release build took 156.72 s and peaked at 891,956 KiB RSS. The matching current web release is a 15,219,353-byte WASM (SHA-256 ea9df1fc70d7ea700de2b9424b43cae1ab35866c0e3dc11f70ea9d033f6e3ca7) and a 7,968,982-byte ZIP; its cached build, optimization and packaging took 227.53 s and peaked at 3,381,032 KiB RSS. These are incremental builds after the cavity setting change, not the clean build pair. Compared with the previous d1833caf runtime snapshot, the native binary grew by 8,112 bytes, WASM by 682 bytes and ZIP by 465 bytes. The exact hashes and commands are in the cavity report. A fresh same-snapshot clean/incremental pair remains to be recorded.


The renderer crate already had screen-space cavity shading, but the eframe project
settings did not expose or pass it. Appearance now has a Cavity shading toggle
under Image quality. It is stored in the project Style, defaults to off for old
documents, and maps into native and web renderer settings. The old-style JSON
compatibility test, Appearance panel preservation test, and eframe renderer
configuration test pass. Two same-build llvmpipe/Vulkan captures of the same
Shaded fixture differ in 979 of 921,600 pixels above channel delta 2 (maximum
channel delta 39), confirming the toggle reaches the renderer. Screenshots,
fixture references, hashes and command are in
`verification/eframe-cavity-control-current-2026-12-05/report.json`. Physical GPU
and browser visual confirmation remain open.

### Native face-style viewport captures (2026-12-05)

The current native renderer was captured in all six document face styles using
the same recessed-top fixture, camera, materials, topology and profile overlays
as the browser style checks. The capture test writes 1280×720 viewport PNGs for
Textured, Shaded, Monochrome, Hidden Line, Wireframe and X-ray in one run. All
six modes are visually distinct; Hidden Line and Wireframe differ in 3,536 of
921,600 pixels at an RGB-channel threshold of 8. This is a targeted style check,
not an exact browser/native pixel comparison: the native adapter is llvmpipe
Vulkan and the browser adapter is Radeon 610M/ANGLE, at different viewport
sizes. Fixture, screenshot hashes, exact command and pixel counts are in
`verification/eframe-native-face-styles-lazy-bvh-current-2026-12-05/report.json`.

### Current renderer viewport capture (2026-12-03)

The current eframe renderer test captured the shared 1280×720 demo viewport on
llvmpipe Vulkan. The image is `verification/eframe-native-viewport-2026-12-03.png`;
its test command, adapter and limitations are recorded in the accompanying JSON.
This confirms a real current-source GPU render on the available software adapter,
not hardware speed or a full interactive native GUI session. The release executable stayed
alive when launched outside the sandbox. The desktop session was locked, so external input
was unavailable, but the app's built-in eframe screenshot hook captured the actual 1920×1080
native editor and viewport in `verification/eframe-native-live-ui-2026-12-03.png`. A three-second
process snapshot reported 88,476 KiB RSS; this one sample is not a steady-state or peak figure
and cannot be directly compared with the browser's WASM heap. See
`verification/eframe-native-runtime-sample-2026-12-03.json`. That sandboxed launch still fails
with `XOpenDisplayFailed`; the later approved X.Org workflow and camera runs below verify
interactive native behavior. Sustained native/web frame-time parity remains unverified.


The full browser suite was rerun on 2026-12-03 against the optimized WASM
hash `e568b620c0994d912cb6278e133a13f29391ad046ebbb18cb44ca858291eca2d` and passed 60/60 scenarios in 260.92 seconds. It covers startup, file
round trips, new-document/tab preservation, Make Component creation/undo, Outliner Hide/Show/Rename, linear and circular Dimensions with live references and undo/redo, renderer Performance preset with persisted settings and undo/redo, Inspector workspace persistence and touch-layout restoration through browser reload, screen annotations, face-attached leader text and area labels with undo/redo, camera orbit/zoom persistence, Camera menu parallel projection and Top view save/reopen, viewport context menu rendering and Zoom Extents activation, Settings edge visibility on a six-face solid with visual confirmation and Undo, rectangle, viewport face selection and Delete,
left-to-right window containment and right-to-left crossing selection,
Ctrl-add, Shift-toggle and Ctrl+Shift-remove selection, double-click surface selection, Reverse Faces and Orient Faces on a closed shell, Move, Rotate, Scale, Eraser, circle, Freehand, Polygon, Rotated Rectangle, Three Point Arc, Tape Measure, Axes, Protractor, Center Arc, Pie, arc, face Offset and selected-edge
Offset creation, analytic curve persistence, Push/Pull box creation and through-hole
cutting, Follow Me sweeps, clipboard, OBJ, SKP 2026 export/import round trip, COLLADA, DXF and GLB exchange exports, imports (OBJ, DXF, GLB and SKP 2026 round trip), Paint Bucket material assignment with Undo, dirty guards and browser
recovery. A native/browser camera replay now confirms identical yaw, pitch, zoom distance, FOV and projection after the same orbit-plus-wheel gesture; saved camera reopening is exact on native and browser. The target differs by at most 0.0011 model units. Native empty-file startup now also matches the browser default camera instead of zooming an empty bounds box. The camera replay and values are in `verification/eframe-camera-orbit-parity-2026-12-03.json`, with both screenshots and replay fixtures alongside it. The comparison does not claim pixel parity because native logical viewport dimensions were not independently captured. The earlier rerun exposed an
intermittent test-harness race: typing could arrive before the command palette's
first-frame focus, so Enter selected its default result and left Drawing Sheets
closed. The test now waits for the focus frame. Browser file opening also waits
for the requested document name, preventing stale startup geometry from satisfying
post-open readiness checks. Tool changes and subsequent viewport clicks also wait
for a rendered pointer-inference frame. Command search actions return focus to the
canvas before keyboard save shortcuts. The isolated sheet-export scenario and full suite pass.
Current build and run details are in
`verification/eframe-web-acceptance-2026-12-03.json`. The tablet workspace screenshot is `verification/eframe-web-tablet-workspace-2026-12-03.png`. The edge visibility captures are `verification/eframe-web-topology-edges-hidden-2026-12-03.png` and `verification/eframe-web-topology-edges-restored-2026-12-03.png`.

Current native verification on the same dirty source passes 50 eframe host tests
(2 manual GPU checks ignored), 217 shared editor tests with Bevy disabled (3
ignored), and 60 renderer tests. The authenticated MCP integration is included in
the passing eframe run using ephemeral localhost access. Exact commands and scope
limits are in `verification/eframe-native-tests-2026-12-03.json`; this still does
not replace an interactive native GUI parity run.

### Large-model scene conversion optimization (2026-12-03)

Browser profiling found repeated topology work while constructing renderer scene
data. Face lookup now uses IDs directly, edge-to-face queries share one mesh view
per active definition, and topology edge/profile conversion is skipped when the
document style does not display those overlays. Wireframe edges and hidden-geometry
ghosts remain available. On the same 72,000-face raw fixture in Chromium on an AMD
Radeon 610M, model-installed-to-surface-upload fell from 109.85 s to 1.62 s and the
first visible confirmation upper bound fell from 111.94 s to 2.47 s. Allocated WASM
capacity fell from 459.4 MB to 413.1 MB; pointer-driven editor cadence increased
from 8.56 to 17.54 updates/s. A separate 7,200-face textured fixture uploaded in
0.64 s and displayed within a 1.62 s upper bound; four Move edits and undo/redo
were verified. GPU timer queries and process RSS were unavailable, and timings
include screenshot polling/capture. Full data and limitations are in
`verification/eframe-large-model-performance-2026-12-03.json`.

A native replay of the current release loaded a separate 18.3 MB 72,000-face
instanced fixture (12,000 definitions and instances) in 14.81 s. Peak process RSS
was 550,420 KiB. Across 90 scripted pointer samples, the application frame
interval was 31.06 ms median / 36.03 ms p95, and renderer CPU encoding was 4.50 ms
median / 5.29 ms p95. The frame intervals indicate about 32 application updates/s
in this run; they are not GPU timings. The Cinnamon session was locked, so these
values need an unlocked interactive rerun before treating them as normal desktop
responsiveness. The saved screenshot, replay script and native hardware details
are in `verification/eframe-native-72k-pointer-profile-2026-12-03.*`. The native
instanced scene and browser raw-topology scene differ in structure, so their
numbers are recorded as separate samples rather than a platform ranking.
The native fixture is recreated byte-for-byte by
`python3 scripts/generate-eframe-large-model-fixture.py --output target/perf-large.rysmo`;
the generated hash matches the profiled fixture.
The same native fixture was also run through the CPU-only I/O benchmarks. Across 21 warmed samples, loading the 18.3 MB file took 299.93 ms median / 324.69 ms p95; serialization took 78.33 ms / 85.71 ms. The separate RSS run measured 107,596 KiB after parsing and releasing the source text, peaking at 148,836 KiB while the 23.98 MB serialized output was also resident. The repeated load/save benchmark asserts a round trip before measuring. These are parser/serializer costs, not total UI-open time; commands, exact samples and limits are in `verification/eframe-native-large-model-io-2026-12-03.json`.
During a separate ten-second no-input interval after loading the same fixture,
the native process used 0.17 CPU seconds (1.7% of one core); RSS changed from
527,648 to 527,692 KiB. GPU utilization and power were not available. These
single-process idle values are diagnostics, not a long-duration battery or
thermal measurement.

An earlier dirty-source snapshot passed an incremental native release rebuild in
144.98 s (43,659,368-byte ELF, 747,472 KiB peak command RSS) and the web release
builder completed in 289 s, producing a 15,208,305-byte WASM and 7,964,912-byte
runtime ZIP. These are source-change rebuild values; the clean-build report above
is from the earlier Dec 2 source snapshot. See
`verification/eframe-current-platform-comparison-2026-12-03.json` for both records.


### Latest release artifacts after camera-start parity fix (2026-12-03)

The final native release rebuild completed in 98 s (43,678,168-byte ELF,
SHA-256 `fc647ce6f86e689545dcd247b5f37949ebb2e7424352afc4dd2b9baa945d2da2`;
RSS was not measured for this rebuild). The web release artifact refreshed in
189 s from the existing target directory and produced a 15,208,335-byte WASM,
6,354,302-byte gzip WASM and 7,964,919-byte runtime ZIP, SHA-256
`e568b620c0994d912cb6278e133a13f29391ad046ebbb18cb44ca858291eca2d`. That exact
WASM then passed all 60 browser scenarios in 260.92 s. These are latest artifact
refresh figures; clean and forced-incremental comparisons remain separately
recorded as earlier controlled builds. See
`verification/eframe-current-platform-comparison-2026-12-03.json`.


The eframe native window now mirrors the legacy title behavior: it displays the active file name, adds `*` while that document has unsaved changes, and removes it after save. The host test covers title changes and suppresses redundant viewport commands; interactive OS titlebar rendering is still platform-dependent.

The eframe web canvas now mirrors the active document title through its `alt`
and `aria-label` attributes, including the unsaved marker. A focused Chromium
workflow verifies open, edit, Undo/Redo, save and reopen against the optimized
WASM build; the exact artifact hash and command are recorded in
`verification/eframe-web-acceptance-2026-12-03.json`. This verifies the canvas
accessible name, not a browser tab title, which remains the static product name.

### Native dirty-close protection (2026-12-03)

A native X.Org replay created unsaved rectangle geometry, issued a normal window
close request, and captured the shared “Save changes” dialog. The log confirmed
the document remained dirty while the dialog was active. Escape canceled closing
and retained the dirty document; Ctrl+S then cleared the dirty state and the window
exited normally. Screenshot, fixture, replay and structured result are recorded in
`verification/eframe-native-close-dialog-2026-12-03.png`,
`verification/eframe-native-close-empty-2026-12-03.rysmo`,
`verification/eframe-native-close-guard-2026-12-03.txt` and
`verification/eframe-native-close-guard-2026-12-03.json`. This verifies the Cancel
path and the normal save/close flow after cancellation; native Save/Don't Save
choices directly from the dialog and non-X.Org window-manager delivery remain open.
A follow-up replay could not start because this shell had no usable X display
connection, so no additional UI result is claimed.

### Native desktop and Android workspace recovery (2026-12-04)

The native eframe host now keeps a private recovery workspace beside the Rysmo
preferences file, or in the host-provided private data directory. It snapshots all
open documents and the component library at the configured interval, restores them
on startup when no file or demo was explicitly requested, and waits for the final
snapshot before closing. A Runtime integration test exercises the timed write,
clean-close flush, next-runtime restore, saved model path and geometry. JSON encoding
and atomic file I/O run on worker threads; document snapshots are cloned on the UI
thread, so clone latency for very large models still needs measurement. Turning
recovery off deletes the existing snapshot. Explicitly discarded tabs and a
discarded component library are omitted, so they cannot reappear on the next launch.

The eframe Android host now enables this service using the internal app data
directory provided by `android-activity`. Settings exposes the recovery toggle
and interval, and Android requests one-second repaint heartbeats while recovery
is enabled so the timer can fire while the viewport is otherwise idle. When the
host observes a focused-to-unfocused transition, it requests a recovery write
ahead of the timer. The write uses the existing background worker; Android may
suspend or kill the process before it finishes, so this is best-effort. iOS stays
excluded until an application-private storage location and lifecycle handling
are implemented.

Nine focused tests cover interval write/restore, immediate lifecycle flush,
newer edits queued during an older in-flight write, active and background tabs,
late-result guards, close flush, disable cleanup and discard handling. A
separate eframe-host test verifies that only a known focused-to-unfocused
transition requests a flush. A separate
round-trip test verifies the recovery toggle and interval persist across restart
and invalid intervals normalize to one minute. The current Android ARM64 target
check and Clippy pass, and a fresh signed debug APK builds with the lifecycle
flush code. ADB cannot start in this sandbox because binding port 5037 is denied,
so actual focus-loss delivery and process-kill restoration remain unverified.
Details, hashes and limits are in
`verification/eframe-android-recovery-current-2026-12-04.json`; the desktop
SIGKILL/relaunch capture, recovery snapshot and screenshot remain in
`verification/eframe-native-recovery-2026-12-03.json`.

### Anti-aliasing mode parity (2026-12-03)

The renderer now keeps FXAA, temporal AA and MSAA as separate modes. FXAA runs
the post-process resolve without temporal history; TAA uses the reprojected
history; native MSAA 4x is used when AO is off. When AO and MSAA are both
selected, native rendering falls back to FXAA as the Bevy editor did. Since the
browser viewport has no MSAA target, a saved MSAA selection uses temporal AA
there instead of silently turning antialiasing off. The preset and persisted
style settings share this mapping.

The eframe host suite passes 58 tests (two manual GPU tests ignored), the
renderer suite passes 60 tests, and the wasm target check passes, and the ignored llvmpipe Vulkan image test confirms MSAA, FXAA and
TAA each change resolved edge pixels from single-sample output, with FXAA and
TAA producing distinct frames. Mode mapping has a focused host test. The refreshed optimized web artifact
(15,209,427-byte WASM, 7,965,420-byte runtime ZIP, SHA-256
`cf524ac0c17e48d90dc44b3e961d66800097e69460951296b7ab587b91adddb8`) passes all
61 browser acceptance scenarios on Chromium 157 / SwiftShader WebGL2. The
incremental release build took 198 seconds and the full browser suite 275.35
seconds. Capturing the interactive Settings UI while switching FXAA and TAA remains open;
see `verification/eframe-antialiasing-2026-12-03.json`.

### Native renderer backend smoke (2026-12-03)

The same ignored GPU workflow passes on llvmpipe Vulkan and surfaceless
llvmpipe OpenGL 4.5. It draws Material, Solid, Wireframe, HiddenLine, XRay and
Monochrome modes with selection, verifies unchanged-scene reuse, and captures
the output images. The scenario now explicitly enables screen-space reflections;
Material and Monochrome also run with ambient occlusion enabled by default. It
passes on both backends (61.90 s on GL, 32.19 s on Vulkan). This is a
pipeline/runtime smoke check, not a feature-quality or performance comparison.
It exposed a real GL bug: the opaque shaded background was
black because GL returned nonzero values for cleared depth pixels. The resolve
shader now uses the HDR target's alpha coverage to identify those background
pixels, and the test asserts opaque white corners in Material, Solid and
Monochrome modes. A software image comparison now has exact equality in Solid,
Wireframe, HiddenLine and XRay; Material's mean absolute RGB error is 0.455/255
(maximum 39 in lit pixels). The transparent-output coverage scenario also passes
on both APIs, and the procedural sRGB sky sample exactly matches its expected
`[150, 178, 228]` value on GL and Vulkan. The atmospheric sky sample still differs between
the backends. Full 192×192 atmospheric sky images have mean absolute RGB error
1.134/255 and RMSE 5.735/255. All 1,625 pixels with any channel error above 3
occur around the horizon (rows 40–149); the top and bottom have none above that
threshold. The center differs by `[38, 37, 31]`. Captured GL, Vulkan and
amplified difference images are checked in beside the backend report. This
localizes the numerical variance on llvmpipe; physical GPU and other-driver
parity remain unverified. Factoring the atmosphere intersection and computing
altitude from horizontal chord distance did not reduce the llvmpipe horizon
mismatch. The cause was the sky shader's ray reconstruction: subtracting two
far-plane world positions in `f32` gave an inaccurate view ray. Building rays from
the camera's forward/right/up axes and projection scales now matches the editor's
camera-ray convention. In the same 192×192 comparison, Vulkan/OpenGL mean absolute
RGB error fell from 1.135/255 to 0.00060/255 in perspective, and orthographic
captures match exactly. Both headless GPU runs pass. Images and commands are in
`verification/eframe-atmosphere-camera-rays-2026-12-03.json`. The resulting web
release also passed all 62 Chromium scenarios after fixing stale-state and pointer
settling races in the Offset and Move browser tests. These are llvmpipe
software-renderer results; physical GPU and cross-vendor parity remain unverified.
See `verification/eframe-renderer-native-backends-2026-12-03.json`.

A separate visual regression now compares the same scene with SSR disabled and
enabled: a glossy metallic floor reflects a green wall, and the test requires at
least 100 pixels to change by three RGB levels. It passes on llvmpipe GL (52.98 s)
and Vulkan (29.05 s). This confirms that the setting changes the rendered image;
reflection accuracy, stability and hardware-GPU quality remain unmeasured.

### Saved-scene camera workflow (2026-12-03)

A Chromium scenario exercises the shared Scenes panel in the eframe
browser host: it captures the current camera into a scene, changes lighting
with a renderer preset, orbits away, then clicks the scene tab and verifies
that the saved camera returns within `1e-8` for numeric fields and the saved
lighting style is restored. The scenario passes on the same
optimized WASM hash. The complete 62-scenario browser acceptance run passes with
this workflow included. This does not cover every scene
property or native scene-manager interaction. See
`verification/eframe-scenes-camera-2026-12-03.json`.

After the sky-ray reconstruction change, the optimized eframe web release rebuilt
in 209 seconds: 15,212,930-byte WASM, 7,964,890-byte gzip runtime and a
7,966,256-byte ZIP. Chromium 157 / SwiftShader WebGL2 passed all 62 acceptance
scenarios on the exact WASM hash
`ebcaa9129cda4a5333ba2a3da2d31a934f00b2816531aa4ab55428a9f4acdfa9` in 292.05
seconds. This run also includes a From Scratch terrain creation scenario that
checks exact bounds, grouped triangulated topology and undo/redo. The full run
exposed timing races in Offset and Move browser inputs; the test harness now waits
for two rendered frames where the prior dirty state could be stale or pointer
movement drives an exact measurement. Atmospheric scattering
is disabled by the shared WASM platform policy, so the browser suite exercises the
changed sky-ray path with the regular sky background; atmospheric output was
compared on native GL and Vulkan. Exact build and browser command are in
`verification/eframe-atmosphere-camera-rays-2026-12-03.json`.
The matching native Linux release from the same dirty worktree took 138.30 seconds,
peaked at 827,452 KiB RSS and produced a 43,959,592-byte x86-64 ELF. These are
warm incremental builds; prior controlled clean builds and Bevy comparisons remain
separate historical snapshots. Full measurements are in
`verification/eframe-current-platform-comparison-2026-12-03.json`.

### Flat-lighting texture display (2026-12-03)

The textured-material browser scenario exposed a renderer mapping error: the
eframe host selected `Solid` whenever lighting was Flat, even when the face style
was Textured. `Solid` deliberately skips texture streaming, so faces showed only
the material's average image colour. The host now uses `Material` for Textured
faces under every lighting mode; Flat lighting still disables scene lighting.
The captured Chromium/SwiftShader viewport now shows the repeated PNG image on
the face in [the texture verification screenshot](verification/eframe-web-textured-face-2026-12-03.png).
The browser workflow writes the same portable project fixture that the current
native Linux release opens; its texture appears correctly in
[the native viewport capture](verification/eframe-native-textured-face-2026-12-03.png).
It also opens Position Texture, draws four editable viewport pins, moves the
face, saves the new perspective UV placement, then undoes just that placement
while retaining the painted material. The live pin controls are captured in
[the texture-position screenshot](verification/eframe-web-texture-position-2026-12-03.png).
The eframe renderer mode unit test and the texture browser workflow pass. The
eframe crate suite passes 58 tests with two manual GPU and microbenchmark tests
ignored. The matched native release rebuild took 112.43 seconds, peaked at
826,592 KiB RSS and produced a 43,959,576-byte ELF; the web release took 165
seconds and produced a 7,966,248-byte distribution ZIP. These are warm
incremental measurements from the same dirty source tree, not clean-build
figures. The
selection-modifier fixture was also separated from the model axes, removing its
ambiguous edge hit; the history workflow uses the frame-synchronized Undo
helper. At this earlier camera-ray milestone, the full browser suite passed 70/70 on WASM hash
`fcd6a60540857623032d3299b7c7ed3f4581c48007994611de26e39f812d787e` in
334.48 seconds; the later 72-scenario run is recorded in the capability section below. It includes endpoint inference snap, editable 3D Text create/Undo/Redo, verified 3DS, FBX 7.4, KMZ and complete 3MF exports, plus the red-edge STL printability warning with confirmed Export Anyway output. This
is Chromium 157 with SwiftShader WebGL2; physical-GPU texture sampling remains
unverified. Full results are in
`verification/eframe-web-acceptance-2026-12-03.json`.

### Web renderer capabilities (2026-12-03)

The WebGL2 renderer produced visible stippling in the atmospheric sky even after
switching from temporal antialiasing to FXAA and allowing the scene to settle.
Atmosphere is therefore unavailable in both browser hosts: the setting remains
in the document format for native projects, but the eframe WebGL host renders its
regular procedural sky fallback. Settings now communicates this limitation and
prevents the saved atmosphere option from being changed in the browser. When a
native project with Atmosphere enabled is opened, the browser preserves that
saved setting while rendering the regular sky fallback. The
native eframe renderer keeps atmospheric scattering enabled. A Chromium
acceptance scenario verifies the disabled browser option, round-trips a project
with Atmosphere enabled, and confirms a saved MSAA 4x choice remains intact. The
settings UI labels that choice as `MSAA 4x (using TAA)` when the browser renderer applies its temporal fallback.
The targeted scenario and the complete 73-case Chromium suite pass on optimized
WASM SHA-256
`10140cdb76baf9a11616850279a6781ed8a0c56c0684fc36a9cb1f31c7f558a3`.
That incremental release build took 173 seconds, with a 15,213,328-byte WASM
and a 7,966,412-byte distribution ZIP. These measurements are from the current
dirty worktree and are not a clean-build comparison. The displayed disabled
control and AA fallback are captured in
`verification/eframe-web-atmosphere-capability-2026-12-03.png`.
The imported-project fallback is captured in
`verification/eframe-web-atmosphere-project-fallback-2026-12-03.png`. F1 and a search for Rotated Rectangle also pass in the same full 72-scenario run; see `verification/eframe-web-help-2026-12-03.json`; camera workflow commands and captures are in `verification/eframe-web-camera-tools-2026-12-03.json`.

### WebGL atmosphere artifact reproduction (2026-12-04)

A controlled experiment temporarily enabled atmospheric scattering in the web
host, rebuilt the optimized browser package, and passed the targeted Chromium
workflow on SwiftShader. Visual inspection of the 1280×800 viewport showed
severe dotted, curved bands across the atmospheric sky. The matched atmosphere
off capture is a smooth gradient; a native project with Atmosphere enabled also
renders the smooth fallback in WebGL while retaining its saved setting. The
shader remains disabled in web builds until the sampling artifact is fixed.
The experiment changed the optimized WASM from 15,218,825 bytes to 15,218,718
bytes, a negligible size difference; the fallback build and its targeted browser
scenario were rebuilt and rerun afterward. Exact hashes, commands and captures
are in `verification/eframe-web-atmosphere-repro-2026-12-04.json`.

Increasing the integration to 32 uniform samples reduced the high-frequency
image residual by only 13.3% while leaving curved bands visible. An adaptive
12/64-sample path reduced the residual by 17.4%, but its SwiftShader diagnostic
dropped to 44.1 FPS / 50.1 ms p95. Both higher-cost variants were rejected; the
final web source and release package use the original 12-step native shader plus
the tested browser fallback. The report includes the matched image crop,
threshold counts, exact artifact hashes and each browser run.

A follow-up tested quadratic intervals to concentrate the fixed 12 integration
samples near dense atmosphere close to a horizon ray. The 1280×800 Chromium
workflow still rendered dotted bands; the blur-residual metric worsened from
2.5483 to 3.5544 and pixels above the 4/255 threshold increased from 6,699 to
8,076. The capture's diagnostic also reported 9.5 FPS and 1,233 ms p95 frame
interval. This variant was reverted. Its exact WASM hash, build command,
capture and measurements are recorded in the same
`verification/eframe-web-atmosphere-repro-2026-12-04.json` report and
`verification/eframe-web-atmosphere-quadratic-2026-12-04.png`.

### Bloom on an opaque background (2026-12-03)

A headless visual regression compares an emissive surface with bloom disabled
and enabled. It found that the resolve shader returned the opaque background
before the glow could affect uncovered pixels. The shader now composites bloom
onto that background and derives halo coverage for transparent output. The
visual assertion passes on both llvmpipe Vulkan (34.92 s) and OpenGL
(82.79 s). This verifies both background modes on software rendering only;
physical-GPU quality remains unverified. Commands and backend details are in
`verification/eframe-renderer-native-backends-2026-12-03.json`.

### Current shared app and native host checks (2026-12-03)

After the bloom change, the Bevy-disabled shared app suite passes 232 tests
(three ignored), the native eframe host suite passes 58 (two ignored), and the
renderer unit suite passes 60 (eight manual GPU checks ignored by default). The
eframe suite's authenticated MCP integration test requires permission to bind a
loopback port; it passed when run with that permission. The targeted bloom image
check also passes on llvmpipe Vulkan and OpenGL, including RGB spread on opaque
backgrounds and alpha spread on transparent backgrounds. This does not verify
physical-GPU quality. The optimized web artifact at that source snapshot passed
all 73 serial Chromium acceptance scenarios (519.347 seconds, 0 failures); the
exact hash and command are recorded in `verification/eframe-parity-check-2026-12-03.json`,
with detailed scenarios in `verification/eframe-web-acceptance-2026-12-03.json`.
At that source snapshot, native portal Open/Save As remained unverified; the later isolated Xephyr test below validates Linux GTK/Zenity picker interactions.

The current dirty source also builds a fresh optimized eframe web package: the
WASM is 15,214,227 bytes and the runtime ZIP is 7,966,583 bytes; incremental
build, wasm-bindgen, wasm-opt and packaging took 210 seconds. The exact WASM
hash is `ac0bc8ae43885648f56133fd8f779b5c83d301f721eac7f35c7d570bbbd02bb4`.
It opened successfully in the in-app Chromium browser, loaded the optimized
WASM and exposed the `Untitled - Rysmo` canvas name. This is a startup smoke
check. At that source snapshot, the exact hash passed the full 73-scenario serial Playwright browser
suite in 519.347 seconds, including actual browser Save As, file-chooser open,
save/reopen geometry, dirty guards, recovery, imports/exports, editing tools and
settings Undo/Redo. Earlier in-app-browser smoke attempts did not expose a file
chooser or confirm Save As; those limitations were specific to that automation
surface and are superseded for web workflows by the complete Playwright run.
At that source snapshot, native portal Open/Save As remained unverified. A later
isolated Xephyr run validates the Linux GTK/Zenity picker path; no input was sent
to the host desktop. These results complement,
but do not replace, the recorded clean and paired native/web build comparisons.

### WebGPU renderer validation (2026-12-05)

The eframe web host supports explicit `?webgl` and `?webgpu` renderer selection
for diagnostics; normal startup uses wgpu's automatic selection and fallback.
Chromium 157 on AMD Radeon 610M / Mesa 26.2.7 now renders the 72,000-face fixture
through `BrowserWebGpu` with 84,741 model-coloured pixels, 57.96 editor updates/s,
21.4 ms p95 editor-update interval and 16.8 ms p95 browser animation-frame
interval. The WebGPU run had zero page errors, console errors or console
warnings. It allocated 390.2 MiB of WASM linear memory and used 4.37 MB of JS
heap; these exclude GPU allocations. GPU timestamp queries are unavailable.
The browser was launched with `--enable-unsafe-webgpu --enable-features=Vulkan
--use-angle=vulkan`; do not pass `--disable-vulkan-surface`, which prevents this
headless browser run from presenting the canvas.

This check found and fixed two real backend issues: both `fwidth` calls in the
sky shader must run before direction-dependent branches, and the WebGPU depth
texture needs `COPY_SRC` for the WebGPU depth-copy path. A renderer unit test
guards the shader derivative ordering and another guards backend-specific depth
usage. The complete renderer crate now passes 62 unit tests; its eight manual
GPU image/timing checks remain intentionally ignored in the default suite. The
WebGPU runtime result and screenshot are in
`verification/eframe-webgpu-large-scene-current-2026-12-05.json`,
`verification/eframe-webgpu-large-scene-current-2026-12-05-raw.json` and
`verification/eframe-webgpu-large-scene-current-2026-12-05.png`.

The current dirty source-input snapshot is
`e074eb4c770b57cc9490d65aa832f9dfc27ead8ec68e7bc4b3906cc3d8805da7`. Matching
clean and incremental release builds now exist for this exact input set. Native
builds took 319.47 / 3.82 seconds and peaked at 936,420 / 86,168 KiB RSS; both
produced the 44,871,344-byte binary with SHA-256
`cc9300e78a51b29539760acdb3484f05da7ddd7f2cfec97b60d7decb1f946b5e`. The web
release pipeline took 318.42 / 92.50 seconds and peaked at 3,379,972 / 945,484
KiB RSS. Both produced the 15,221,417-byte WASM (6,357,529 gzip; SHA-256
`73ae1559b5afd3d11fee0078331e4c8a15ff093a9770aed4cc091c6fafc73e51`) and
7,970,238-byte ZIP (current SHA-256
`d284b0e6f6de48ffeabb0247c86cb6008bb5354dad62b24a7c608ee106b5488f`).

The exact release binaries were profiled with the 72,000-face / 144,000-edge
fixture at 1280×800 on Radeon 610M. Native Vulkan measured 2.033 ms median / 3.191
ms p95 frame interval, 0.532 / 1.032 ms median / p95 renderer encoding, and
418,312 KiB process peak RSS. WebGPU rendered 84,741 coloured model pixels at
58.66 editor updates/s (26.8 ms p95 update interval); WebGL rendered 84,747 at
55.91 updates/s (32.7 ms p95). Both browser backends had zero page/console errors
or warnings. WebGPU scene-core mean absolute channel error against native was
0.00012 with a 1.0 silhouette IoU. WebGL scene-core error was 0.021036 with
0.999807 silhouette IoU; toolbar exact-pixel fraction was 0.992778. Full-screen
metrics include browser overlays and status-bar differences. Detailed commands,
memory caveats, build logs, captures and backend reports are in
`verification/eframe-current-release-build-runtime-webgpu-2026-12-05.json`.
The Dec 4 backend selection measurements remain historical context in
`verification/eframe-web-backend-acceptance-2026-12-04.json`.

### Prior warm release pair before settings extraction (2026-12-04)

After rebuilding the Linux native eframe executable from the same dirty source
tree as the web artifact, the warm native release build took 134.34 s and peaked
at 822,388 KiB RSS; its ELF is 43,942,176 bytes. The complete web release took
116.21 s and peaked at 915,876 KiB RSS; Cargo reused its wasm output, while the
measured command still ran wasm-bindgen, wasm-opt and ZIP packaging. The web WASM
is 15,216,032 bytes (6,356,581 gzip), and the distributable ZIP is 7,967,323
bytes. These are incremental builds with different target pipelines, not a
clean-build comparison. Exact commands, hashes and artifact sizes are in
`verification/eframe-exact-current-build-comparison-2026-12-04.json`; controlled
clean builds remain in the 2026-12-03 comparison file above.

### Prior-source 72k native/web runtime snapshot (2026-12-04)

At that point, the native binary and WASM were replayed against the same
72,000-face fixture and 90-point path on the AMD Radeon 610M. Native Vulkan
used a per-process `WINIT_X11_SCALE_FACTOR=1` override to match the browser's
1280×800 viewport without changing system DPI. It measured 39.65 ms median /
47.93 ms p95 frame intervals, 1.23 ms median renderer encoding and 410,376 KiB
peak RSS. Browser WebGL2 measured 19.22 editor updates
per second, with 62.1 ms median / 84.7 ms p95 input intervals; its RAF interval
was 50.1 ms median / 83.3 ms p95. The timing counters differ by host stage and
the browser exposes no GPU timestamp or process RSS, so this is not direct
frame-time or memory equivalence. Both 1280×800 captures show the same plane,
axes and matching “On Edge” inference marker; the browser image also contains its
temporary profiling overlay. Captures, hashes, fixture details and commands are in
`verification/eframe-native-web-runtime-current-2026-12-04.json` and the paired
PNG files beside it.

### Earlier exact-source web runtime profile (2026-12-04)

The WASM SHA-256 `690d9ef856b3b56716177ccc806dc46fec300c10765a156bcd14e08b37624b1e`
from that source snapshot was staged with the same 72,000-face / 96,000-vertex fixture and measured in
Chromium 157 on the AMD Radeon 610M through WebGL2/ANGLE. The renderer showed
84,747 model-coloured pixels; the 90-point cursor path produced 29.49 editor
updates/s with 54.2 ms median / 64.3 ms p95 event intervals. RAF intervals were
16.7 ms median / 50.1 ms p95. WASM linear memory allocated 413,270,016 bytes and
the JavaScript heap used 3,568,228 bytes. The browser reported no page or console
errors; GPU timestamps and comparable process RSS were unavailable. The
[web capture](verification/eframe-web-72k-current-exact-web-2026-12-04.png)
includes its profiling overlay. Exact command, fixture hash and metrics are in
`verification/eframe-native-web-runtime-exact-current-2026-12-04.json`.

A same-source native replay against that web artifact was attempted with an
app-local input script. A later X11 follow-up reached display `:0` and the Radeon
DRM device, but stalled before the first profile sample or screenshot. The exact
paired native/web profile for the later material-cache source snapshot is now
recorded at the end of this document. No global pointer or keyboard events were
sent.

### Renderer style conversion audit (2026-12-04)

The host mapping test now checks all six face styles under Flat, Sun and Studio
lighting. A scene-adapter regression test also verifies that an explicitly
painted edge keeps its material colour in `ByMaterial` mode while unpainted
edges keep the standard dark colour. The host's style-to-renderer conversion is
now a pure function with tests for hidden-line overrides, native shadows and
atmosphere, browser/photo restrictions, studio panorama intensity, fog, AA,
exposure, X-ray opacity, and physical-pixel line scaling. The full eframe suite
passes (62 library and 5 binary tests; 2 manual checks are ignored).
`cargo fmt --all -- --check` plus `git diff --check` pass. The renderer's
existing headless image checks cover the six output modes and section-overlay
width; these tests strengthen settings conversion but do not complete the
remaining full visual-parity audit.

The ignored native GPU capture now constructs the shared demo scene and uses
the same production style-to-renderer conversion before rendering a 1280×720
image. On 2026-12-04 it passed with Mesa llvmpipe LLVM 20.1.2 / Vulkan; visual
inspection confirmed the demo geometry rendered with its material colours and
depth-tested faces. This gives a reproducible native renderer image using the
host's actual settings mapping. It is still a headless software-adapter capture,
so it does not validate the native window, interactive UI, hardware-driver
quality or native/web pixel parity. The image hash, command and adapter details
are in `verification/eframe-native-viewport-exact-2026-12-04.json` and the
[captured viewport](verification/eframe-native-viewport-exact-2026-12-04.png).

### Exact-source renderer settings build and browser acceptance (2026-12-04)

The current dirty source was built from an initially empty target directory,
then rebuilt after touching only the eframe host source file. Native clean and
incremental release builds took 262.92 s / 95.00 s, with peak RSS of 967,072 /
776,092 KiB. Both produced the same 43,942,592-byte Linux executable. The clean
and incremental web release pipelines took 361.29 s / 160.12 s, with peak RSS of
3,374,840 / 3,381,716 KiB. Both produced the same 15,216,399-byte WASM
(6,356,698-byte gzip) and 7,967,440-byte ZIP. This exact WASM passed all 73
serial Chromium acceptance tests in 369.58 s. Build commands, artifact hashes
and sizes are in
`verification/eframe-exact-current-build-comparison-2026-12-04.json`; the
acceptance command and result are in
`verification/eframe-web-acceptance-current-2026-12-04.json`. These clean and
incremental results use the same source snapshot. The large-model native/web
runtime and memory comparison for that source hash was completed later in this
document under “Exact-source native and web large-model runtime profile”. The
later report pairs the exact clean/incremental artifact hashes with the 72k
fixture; it supersedes the earlier outstanding note here.

### Paired rebuild and runtime profile after desktop file-replay changes (2026-12-04)

After routing scripted native `open PATH` / `save PATH` through the host
file-worker and constraining that replay harness to desktop targets, both release
artifacts were rebuilt from the same dirty source tree. Native rebuild took
111.87 s with 830,568 KiB peak RSS and produced a 43,942,464-byte Linux binary
(SHA-256 `f62c722bba10d6aef8c51d3904e96eca6d210fbf7e397fa72c61b809433617ce`).
The web release pipeline took 66 s and produced a 15,216,399-byte WASM file
(6,356,694-byte gzip; SHA-256
`73f925e89044a0b1d9d307dbe8ea79fafc3a121f93e5379ec53af9216a679690`) and a
7,967,436-byte ZIP. This is a paired incremental rebuild, not a clean-build
measurement; the earlier clean/incremental RSS measurements above were taken
before the desktop-only harness refactor.

The new WASM hash is stable over two repeated release builds. It differs from
the previously accepted hash despite the latest source changes being behind
desktop-only cfgs, so the complete Chromium suite was rerun instead of assuming
behavioral identity: 73 passed, 0 failed in 430.99 s. The exact build, test and
profile commands are in
`verification/eframe-current-paired-rebuild-runtime-2026-12-04.json`.

The same artifact rendered the 72,000-face fixture (144,000 edges) in Chromium
157 on the AMD Radeon 610M through WebGL2/ANGLE. A 90-point cursor path produced
29.21 editor updates/s (54.9 ms median / 64.8 ms p95 event intervals); RAF was
16.7 ms median / 50.1 ms p95. The viewport exposed 84,747 model-coloured pixels,
and the “On Edge” inference marker is visible in the [runtime capture](verification/eframe-web-72k-replay-current-inference-2026-12-04.png).
WASM linear memory allocated 413,270,016 bytes and JavaScript heap rose from
3,682,904 to 3,999,951 bytes. Chromium process RSS and GPU execution timestamps
were unavailable. The [initial capture](verification/eframe-web-72k-replay-current-2026-12-04.png)
and full metrics are in the report above. A later exact-source native UI runtime
replay was captured on Xephyr through CPU llvmpipe; the result and its comparison
limits are recorded in `verification/eframe-native-web-runtime-material-cache-2026-12-04.json`.

### Isolated native and browser replay (2026-12-04)

The exact current native executable and optimized WASM were replayed against the
same 72,000-face / 144,000-edge fixture, 1280×800 viewport and 90-point cursor
path. Chromium 157 used the AMD Radeon 610M through ANGLE/Vulkan: its 90 editor
updates measured 62.0 ms median / 100.4 ms p95 intervals, with 16.7 ms median
RAF intervals, 413,270,016 bytes allocated WASM memory and a 3.52 MB JS heap.
The native binary ran in isolated Xephyr, where lack of DRI3 forced llvmpipe
Vulkan: eframe frame intervals measured 164.56 ms median / 204.32 ms p95,
render encoding 114.69 / 147.13 ms, and process peak RSS was 783,944 KiB. These
timings do not compare equivalent GPU adapters or scheduling stages. Both
captures were visually reviewed and show the same pink plane, axes and “On Edge”
inference marker; they establish a visual sanity check, not pixel parity. The
browser run requested software GL but diagnostics proved it still selected the
AMD GPU, so the report records that discrepancy. Commands, hashes, memory limits
and screenshots are in
`verification/eframe-native-web-runtime-xephyr-current-2026-12-04.json` and its
paired PNG captures.

### Exact-source native workflow replay (2026-12-04)

The 43,947,576-byte native release binary used for the paired build report
(SHA-256 `232b6dadd621ea55fb5a48ee87e9647272d848f9bf9cd2e4f78c4f203206d6cd`)
was run on isolated Xephyr with llvmpipe Vulkan at 1280×800. The replay opened
an empty model from a native path, drew a rectangle, verified Undo and Redo,
saved through Ctrl+S, checked that the dirty flag cleared, captured the editor
and exited normally. The complete event sequence, model hash, screenshot and
runtime/RSS measurements are in
`verification/eframe-native-roundtrip-current-2026-12-04.json` and the
[native editor capture](verification/eframe-native-roundtrip-current-2026-12-04.png).
The GTK/Zenity Open and Save As pickers both passed on Xephyr: Open changed the
active document title to the selected model, and Save As created and parsed a
valid `.rysmo` file from a name entered without its extension. Captures are in
`verification/eframe-native-file-picker-open-current-2026-12-04.png` and
`verification/eframe-native-file-picker-save-as-current-2026-12-04.png`; hashes
and output validation are in the workflow JSON. No input was sent to the host
desktop.

### Current browser acceptance and face-style coverage (2026-12-04)

The current optimized eframe WASM (SHA-256
`f710c5b6bf9ed2e9e3c2dd0f8a51ed1348dd22aed98f0d1ed070f1f57bf48c6a`,
15,215,703 bytes) passes all 79 serial Chromium scenarios in 385.50 seconds.
Six scenarios now load the same saved box model and independently verify that
Textured, Shaded, Monochrome, Hidden Line, Wireframe and X-Ray styles persist
and produce distinct viewport captures. The PushPull and selection-modifier
workflow checks now wait for their actual committed editor state instead of
relying on a pre-existing dirty flag. The command, browser version, artifact
hash and result are recorded in
`verification/eframe-web-acceptance-material-cache-2026-12-04.json`; images and
pixel-difference measurements are in `verification/eframe-face-styles-2026-12-04.json`.
This verifies the browser workflows and visible face-style output; it does not
establish native/web pixel parity or physical-device acceptance.

The staged web ZIP was also checked against its distribution directory: all 13
archive members match byte for byte, ZIP CRCs and member paths are valid, required
license and renderer notices are present, referenced runtime files are included,
and the build report matches the packaged WASM hash and ZIP size. ZIP timestamps
and permissions are normalized by the builder; two consecutive packages of the
same staged files produced identical bytes. A complete rerun of
`scripts/build-eframe-web.sh web-release` also reproduced the same 15,215,703-byte
WASM hash and 7,967,149-byte ZIP; the packaging pipeline took 190 seconds in
this run. The archive SHA-256 is
`b49410ee3e77e74dd0386649fa762981a763909ca9cea88671ac60316e9c50b9`. The
reusable verifier is `scripts/verify_eframe_web_package.py`; its report is
`verification/eframe-web-package-audit-2026-12-04.json`. Startup through an HTTP
server was not exercised in this sandbox, where local port binding is denied;
the exact packaged WASM is covered by the 79-scenario Chromium acceptance run
above.


### Exact-source native and web large-model runtime profile (2026-12-04)

The native binary and optimized WASM match the paired current build report
(SHA-256 `232b6dadd621ea55fb5a48ee87e9647272d848f9bf9cd2e4f78c4f203206d6cd`
and `f710c5b6bf9ed2e9e3c2dd0f8a51ed1348dd22aed98f0d1ed070f1f57bf48c6a`).
Both ran the same 72,000-face / 144,000-edge file, 1280×800 viewport and
90-point cursor path. The current native run completed on isolated Xephyr with
Vulkan/llvmpipe: frame intervals were 118.821 ms median / 131.872 ms p95,
render encoding was 106.048 / 115.870 ms, and peak RSS was 770,796 KiB. WebGL2
through ANGLE on the AMD Radeon 610M recorded 57.68 editor updates/s, with
16.6 ms median / 19.7 ms p95 editor-update intervals and 16.8 ms p95 RAF
intervals. The adapter and timing stages differ, so these numbers establish
reproducible current-source runtime samples, not a direct native/web performance
ratio. Native and browser memory figures are also not comparable. Both captures
show the same visible plane, axes and “On Edge” inference marker; the browser
capture includes profiling instrumentation. Full hashes, raw native samples,
commands, screenshots and limits are in
`verification/eframe-native-web-runtime-material-cache-2026-12-04.json` and the
[native capture](verification/eframe-native-72k-material-cache-current-2026-12-04.png).


### Current-source native camera persistence (2026-12-04)

The current native binary replayed middle-button orbit and wheel zoom on Xephyr,
saved the resulting camera to a `.rysmo` file and reopened that file in a second
process. The full saved and reopened documents are byte-identical; camera target,
distance, yaw, pitch, field of view, projection, eye height and roll match exactly.
The current native camera screenshot and replay scripts are
[here](verification/eframe-native-camera-parity-current-2026-12-04.png),
`verification/eframe-native-camera-parity-current-2026-12-04.txt` and
`verification/eframe-native-camera-reopen-current-2026-12-04.txt`; the saved
file, hashes and exact camera values are in
`verification/eframe-native-camera-material-cache-2026-12-04.json`. Xephyr uses
CPU llvmpipe, so this validates native input and persistence, not hardware GPU
quality or pixel parity with the browser.


### Current-source native standard-view menu (2026-12-04)

On the current eframe binary, the native replay opened Camera → Standard views,
selected Top, then used Camera → Previous view. The Top view document stored yaw
−π/2 and pitch π/2. Previous view restored the original camera exactly and the
saved `.rysmo` file was byte-identical to the starting document. The same build
also toggled Parallel projection on and back off through the menu, restoring the
original `.rysmo` file byte for byte. The actual menu
replay, model snapshots, screenshot and hashes are in
`verification/eframe-native-standard-view-material-cache-2026-12-04.json` and
its linked artifacts. The same current build selected all seven standard views through the native menu
and saved each resulting camera; the exact poses and hashes are included in the
same verification JSON. The parallel toggle screenshot and saved files are also
included. Camera inference interactions and GPU hardware quality remain open.


### Current-source native camera tools (2026-12-04)

The current native binary also passed a scripted UI replay of Position Camera,
Look Around and Walk. Position Camera snapped to the ground plane and set eye
height to 1.6764 m; Look Around changed yaw/pitch while preserving the eye within
5.4e-10 model units; Walk moved the eye 0.3375 m. The three saved model states,
replay, screenshot, raw camera data and commands are in
`verification/eframe-native-camera-tools-material-cache-2026-12-04.json` and its
linked artifacts. Xephyr uses CPU llvmpipe, so physical-GPU visual acceptance
remains open.


### Current-source native Pan and Zoom Window (2026-12-04)

The current native binary selected Pan and Zoom Window from the top toolbar and
performed both gestures through the editor viewport. Pan changed the camera
target while retaining its distance; Zoom Window then reduced framing distance
from 9.0 m to 4.8795 m. Both camera states, the exact replay script, screenshot,
hashes and commands are in
`verification/eframe-native-pan-zoom-window-material-cache-2026-12-04.json` and
its linked artifacts. This was an isolated Xephyr/llvmpipe run.

### Final-artifact native and web runtime sample (2026-12-04)

A fresh paired runtime sample now uses the final Clippy-clean web artifact
(WASM SHA-256
`3fc1531530a790df1055952efdd4360ca15fe92c4a92cc297bc9c56909c1d0a8`) and the
paired current native binary (SHA-256
`5e7573343383d77e751b316341e1bfe7a1abf700c7b3c9e0b8266393df784133`). The
same 72,000-face / 144,000-edge / 96,000-vertex document, 1280×800 viewport and
90-point pointer path were used. Native Xephyr/Vulkan on CPU llvmpipe recorded a
127.598 ms median / 177.677 ms p95 frame interval, 114.591 / 153.716 ms render
encoding, and 760,732 KiB peak process RSS. Chromium WebGL2 on the AMD Radeon
610M through ANGLE recorded 56.59 editor updates/s (16.9 ms median / 25.1 ms
p95), 16.8 ms p95 RAF intervals, 413,270,016 allocated WASM bytes and a
4,458,730-byte JS heap. Both screenshots show the same plane, axes and “On
Edge” inference marker; the browser capture includes its profiling overlay.
These are not a direct renderer or memory ratio: the GPU adapters differ, the
native adapter is software-rendered, and the memory measurements cover different
process domains. Hardware-native GPU timing and browser process RSS remain
unavailable. The commands, hashes, raw 90 native samples, browser telemetry and
captures are in
`verification/eframe-native-web-runtime-final-touch-2026-12-04.json`,
`verification/eframe-native-runtime-final-touch-2026-12-04.txt`,
`verification/eframe-web-runtime-final-touch-2026-12-04.json`,
`verification/eframe-native-72k-final-touch-2026-12-04.png` and
`verification/eframe-web-72k-final-touch-2026-12-04.png`.

### Exact-source web acceptance after Inspector geometry-count fix (2026-12-04)

After adding expanded face/edge counts for nested and repeated component
instances, the optimized eframe browser artifact was rebuilt. The exact WASM
(SHA-256
`f443d498d1e7b034d516e4ab5685b9759fe64833cadce6f3acfea3a6b117f424`,
15,218,132 bytes) and distribution ZIP (7,968,455 bytes) passed all 80 serial
Chromium acceptance scenarios: 80 passed, 0 failed or skipped, in 812.38 s.
The web release pipeline took 181 s. Exact command, browser settings, artifact
and archive hashes, and test result are recorded in
`verification/eframe-web-acceptance-geometry-counts-2026-12-04.json` and
`target/eframe-web/build-report.json`. This supersedes earlier browser
acceptance entries for older WASM hashes. Current native Help and Inspector
workflows, including 7,200 expanded faces and 14,400 edges for an instanced
fixture, are recorded in
`verification/eframe-native-help-inspector-current-2026-12-04.json`.

The Rust regression checks for the same change also pass: all 237 app tests and
372 model tests pass (three app and two model benchmark tests are ignored), and
Clippy is clean for `rysmo_model`, `rysmo_app` and `rysmo_eframe` with warnings
denied. Formatting and whitespace checks pass. These results are included in
the acceptance JSON alongside the exact web artifact provenance.

The current distribution ZIP was independently checked as well: all 13 files
match the staging directory, the ZIP paths and CRCs are valid, required license
and renderer notices are present, local asset references resolve, and the
embedded build report matches the current WASM. The archive SHA-256 is
`f7b7f664e5245f4aad7313e4f42ed10d12da84dd4834a7c69660a12db9cb4514`; see
`verification/eframe-web-package-geometry-counts-2026-12-04.json`.

### Desktop GLES fallback and current runtime captures (2026-12-04)

The desktop `wgpu` dependency now includes GLES alongside Vulkan, Metal and
DX12. This provides a selectable backend for Linux/X11 environments where
Vulkan surface presentation needs DRI3. On this machine, `WGPU_BACKEND=gl`
created a native window and rendered the 72,000-face model through llvmpipe in
Xephyr; the same model opened in browser WebGL2 on the Radeon 610M. The native
binary is 44,846,064 bytes, an increase of 912,952 bytes over the preceding
Vulkan-only binary. Adding GLES required a 295.16 s release rebuild (769,864
KiB peak RSS); this was a backend-expansion rebuild, not a clean-from-empty
measurement. macOS arm64, Windows GNU and Windows MSVC checks pass with the
expanded backend feature set.

The exact native binary automatically selected Vulkan on llvmpipe and completed
the same 90-point path used by the browser. Native render encoding measured
142.1 ms median / 287.2 ms p95, frame intervals 999.6 ms median / 1,956.0 ms
p95, and peak RSS 775,016 KiB; the replay took 228.20 s. The exact current web
WASM was profiled through ANGLE/WebGL2 on the Radeon 610M: 54.2 editor updates/s,
16.9 ms median / 30.8 ms p95 editor-update intervals, 413,270,016 allocated
WASM bytes and 3.85 MB JS heap. Chromium process RSS and GPU timestamps were
unavailable. These timings do not form a hardware-matched performance ratio:
native rendering uses CPU llvmpipe while the browser uses the AMD GPU, and memory
measurements cover different process domains. A separate forced-GLES smoke test
also rendered the native editor on Xephyr, confirming the new desktop fallback.
The paired 1280×800 screenshots were compared without resampling or colour
correction: the magenta model silhouette IoU is 0.999541, scene-core mean
absolute channel error is 0.151493/255, and toolbar error is 0.011287/255.
The whole-image error is 7.304260/255, largely due to browser diagnostics and
different status-bar contents. Script, regional metrics, image hashes and
limitations are in `verification/eframe-native-web-visual-quality-2026-12-04.json`
and `scripts/compare-eframe-screenshots.py`. Runtime commands, fixture and
telemetry remain in `verification/eframe-native-web-runtime-geometry-counts-2026-12-04.json`.

### Current native renderer and host regression tests (2026-12-04)

On the current source, all 60 shared renderer unit tests pass and all 69
non-network eframe host unit tests pass (two manual GPU/benchmark tests are
ignored). The authenticated TCP MCP integration test is separately blocked by
the sandbox refusing localhost listener creation (`PermissionDenied`); it is
not counted as a passing test. Exact commands and outcomes are recorded in
`verification/eframe-native-core-tests-sandbox-2026-12-04.json`. The same test
run confirms the rendering adapter covers all six face styles, topology edges,
hidden ghosts, section cuts, materials and camera projection in headless tests;
native hardware-GPU visual acceptance remains open.

### Native prepared-export extension handling (2026-12-04)

The prepared-export path used by SKP, KMZ and 3DS/FBX bundles previously added
an extension only when the file dialog returned no suffix. If the user typed a
different suffix, the bytes could be saved under a misleading filename. The
shared `data_files::required_extension` helper now preserves the selected
format's suffix case-insensitively and replaces missing or mismatched suffixes;
the ordinary native Save, OBJ and other export dialogs use the same helper.
Android/iOS workspace output names now use the same replacement rule, while
Open and import paths remain validated against their requested formats. The
portable workspace also lists and accepts uppercase extensions. Android arm64,
iOS arm64, macOS arm64, Windows GNU and Windows MSVC cross-target checks pass
on this source; exact commands, input hashes and limitations are in
`verification/eframe-export-path-cross-target-check-2026-12-04.json`. Tests
cover SKP, KMZ, FBX, ZIP bundles, alternate and uppercase suffixes, and a
trailing dot. A positive native worker test prepares both 3DS and FBX from a
face model, checks their binary signatures, and confirms export leaves model
content, undo history, and dirty state untouched. The full command
`cargo test --locked --offline -p rysmo_app --lib` passes 239 tests (3 manual
benchmarks ignored), and
`cargo clippy --locked --offline -p rysmo_app --lib -- -D warnings` passes.

### Current paired release build after desktop backend expansion (2026-12-04)

The current source was built in separate empty native and web Cargo target
directories, then rebuilt incrementally without source changes. The Linux
native release binary is 44,846,064 bytes: 289.98 s and 952,748 KiB peak RSS
from an empty target, then 0.69 s incrementally. The optimized WASM is
15,218,132 bytes (6,356,703 gzip); its 7,968,455-byte downloadable ZIP took
328.90 s from an empty target and 78.00 s incrementally. The repeated builds
produced matching hashes. Web elapsed time includes wasm-bindgen, wasm-opt and
ZIP creation; Rust compile/link alone took 220 s clean and 8.27 s incremental.
Exact commands, tool versions, input-tree hash, sizes, hashes and limits are in
`verification/eframe-build-comparison-current-backends-2026-12-04.json`. The
WASM hash matches the current 80-scenario acceptance and package-verification
records. The native ELF and browser ZIP are distinct delivery formats, so their
sizes are reported separately.

### Current-source regression rerun after recovery wait adjustment (2026-12-04)

The renderer suite passes 60/60; the eframe host suite passes 69/69 with its
loopback-only MCP test filtered and two manual GPU/benchmark tests ignored. The
shared app suite passes 239/239 with three manual benchmarks ignored. Its first
parallel run exposed a ten-second timeout in the test helper that waits for the
native recovery worker; the same test passed alone in 2.2 seconds. The helper now
allows 30 seconds, matching the recovery module's existing worker-test timeout,
and the complete app suite passes under parallel execution. This changes only
test waiting, not recovery behavior. App-library Clippy with `-D warnings`,
workspace rustfmt check and `git diff --check` all pass. Commands and results are
in `verification/eframe-current-regression-rerun-2026-12-04.json`.

### Web atmospheric shader investigation and restored fallback (2026-12-04)

Further controlled browser experiments ruled out both antialiasing and the
multiple-scattering lookup table as the primary source of the WebGL sky's dotted
curved bands. With the shader enabled, bands remained with TAA, FXAA and AA off.
Zeroing the LUT contribution also left the same visible pattern (2.6490
8-bit-channel high-frequency residual; 6,495 of 50,400 crop pixels above 4/255,
compared with 2.5483 and 6,699 pixels for the earlier atmospheric-on image).
The A/B screenshots, hashes, measurement method and experiment build are in
`verification/eframe-web-atmosphere-repro-2026-12-04.json`; the LUT-off image is
`verification/eframe-web-atmosphere-no-lut-2026-12-04.png`.

The WebGL atmosphere gate is restored. The current release WASM has SHA-256
`9de69dfc5027962ad29b872a8de625ab803ecfd06f4b448c45fce1ff065004e6` (15,218,825
bytes), and its ZIP is 7,968,750 bytes. The targeted Chromium test confirms the
setting is unavailable in the browser, saved native atmosphere settings remain
in the document, and the ordinary sky fallback renders without console errors.
The paired renderer unit test, formatting check and whitespace check pass. Keep
WebGL atmosphere disabled until a shader fix passes visual review; native
atmosphere remains enabled.

### WebGL bloom enabled in the eframe renderer (2026-12-04)

The legacy Bevy WebGL limitation did not apply to the standalone eframe renderer:
its mip-chain bloom and energy-add composite work on the WebGL-compatible OpenGL
backend. A lit scene with emissive material now enables bloom in both native and
browser hosts. The host configuration test, a real GL/llvmpipe headless renderer
test (including emission outside the surface on opaque and transparent output),
and a Chromium WebGL2 smoke with a glowing cube all pass. The screenshot shows the
halo in the rendered viewport; the browser test reports no page or console errors.
The targeted check and artifact hashes are in
`verification/eframe-webgl-bloom-2026-12-04.json`; the E2E scenario is
`tests/web/bloom.test.mjs` and is included in the local `tests/web` package test
command. The browser check used an unoptimized development WASM build (32,416,861
bytes) on SwiftShader. The optimized release size and a full browser-suite run
against the bloom-enabled artifact remain to be measured.

### Full native eframe host test suite including MCP (2026-12-04)

The complete host library suite was rerun with local TCP enabled, so the
previously sandbox-blocked authenticated MCP integration is now included: 70
passed, 0 failed, and 2 manual GPU/benchmark tests ignored. This also covers
renderer conversion, input/touch routing, context menus, tool previews,
selection overlays, scene caches and window state. The exact command and counts
are in `verification/eframe-native-host-tests-2026-12-04.json`. This removes the
localhost test limitation for this run; it does not resolve the separate
physical-GPU and cross-platform runtime checks listed above.

### Native linear dimension workflow (2026-12-04)

An isolated Xephyr replay now exercises actual native pointer and keyboard input
for a linear dimension. It measures the square's 2 m top edge, applies a 0.5 m
offset, saves the associated endpoint references, then uses Undo and Redo. The
Redo document is byte-identical to the created document, and the captured native
viewport shows the dimension above the edge. The exact release binary hash,
replay script, source/created/undo/redo documents, screenshot and measurement
are recorded in `verification/eframe-native-dimension-current-2026-12-04.json`.
The run uses Vulkan on llvmpipe through Xephyr, so physical-GPU quality remains
unverified.

A second native replay verifies the separate analytic-curve dimension path. It
creates a circle, selects its curve, applies a 0.5 m offset diameter, then checks
Undo leaves the circle while removing its dimension and Redo restores the exact
created file. The viewport capture visibly shows the diameter annotation. The
binary hash, input replay, serialized states and screenshot are recorded in
`verification/eframe-native-radial-current-2026-12-04.json`. This expands native
annotation coverage beyond the 2 m linear dimension workflow above; GPU quality
and native/browser pixel parity remain outside this software-renderer replay.

Native annotation coverage now also includes screen text. The replay enters
`Rysmo native note` through the native New Text dialog, verifies normalized
screen placement in the saved document, and checks Undo and Redo snapshots; the
note is visible in the screenshot. The release binary, inputs, files and hashes
are in `verification/eframe-native-screen-text-current-2026-12-04.json`.

Native pointer acceptance now covers both attached text variants as well. A
leader drag stores a face anchor and view-based leader; double-clicking a second
point on the face creates its `2.000 m²` area label without a leader. Undoing the
area label preserves the leader, and Redo returns to a byte-identical saved
state. Exact replay, files, hashes and native screenshot are in
`verification/eframe-native-attached-text-current-2026-12-04.json`.

Native context-menu acceptance now uses a real face model: right-click selects
the target face and opens the Selection menu without dirtying the document.
Zoom Extents closes the menu, frames the model, preserves the selection and
saves the camera. The two native captures, replay, file and hashes are in
`verification/eframe-native-context-menu-current-2026-12-04.json`.

### Current-source native saved-scene workflow (2026-12-04)

An isolated native eframe replay creates `Scene 1` from the current view, changes
the renderer to the Quality preset (Sun lighting and shadows), orbits the camera,
and restores the saved scene from its top tab. The orbit changes the saved camera
from yaw/pitch `-1.1/0.5` to `-1.82/0.94`; after scene restore, the saved model is
byte-identical to the original scene file. A second native process reopens that
restored file and saves it again; the reopened round trip has the same SHA-256.
The Settings, scene manager and restored viewport captures, model states, input
scripts, hashes and native binary identity are recorded in
`verification/eframe-native-scenes-current-2026-12-04.json`. This verifies the
Linux eframe scene capture/restore/save path on Xephyr with llvmpipe Vulkan. It
does not establish physical-GPU quality or cross-platform window behavior.

### Paired native/web run on Radeon 610M (2026-12-04)

The 72,000-face / 144,000-edge raw fixture and deterministic 90-point pointer
path were replayed at 1280×800 on the same AMD Radeon 610M: native Vulkan/RADV
on X.Org and browser WebGL2 through ANGLE/OpenGL. The native host delivered a
16.65 ms median frame interval (17.08 ms p95) and 0.53 ms median renderer
encode time; the browser recorded 57.94 editor updates/s with a 16.7 ms median
and 19.8 ms p95 update interval. These are similar interactive rates, though
the native frame interval and browser editor-update cadence are not identical
timers. Browser GPU timer queries were unavailable.

The native run took 8.49 seconds total, including startup, file load, warmup,
90 pointer samples, screenshots and shutdown; process peak RSS was 416,064 KiB.
The browser's first-visible confirmation was 4.275 seconds and 1.962 seconds
after model installation; these are polling/capture upper bounds, so they are
not a direct startup race. Browser WASM memory capacity was 413,270,016 bytes
and JavaScript heap was 3,715,048 bytes after profiling. Chromium process RSS
was unavailable, so those browser values cannot be compared directly with native
process RSS.

Paired final captures after the same pointer path give silhouette IoU 0.999807,
scene-core mean channel error 0.021/255 and toolbar error 0.002748/255. Whole
image error is 7.19/255, largely because the browser capture includes its
performance overlay and the status bars differ. The exact native binary and web
WASM hashes/sizes, commands, renderer identities, raw telemetry, screenshots and
image metrics are in
`verification/eframe-native-web-runtime-amdgpu-current-2026-12-04.json` and
`verification/eframe-native-web-visual-quality-amdgpu-final-2026-12-04.json`.
This compares two APIs and driver paths on one GPU model; it does not establish
cross-vendor or other-platform parity. Clean/incremental build timings remain in
`verification/eframe-paired-build-comparison-amdgpu-final-2026-12-04.json`.

### Current native renderer backend matrix (2026-12-04)

The renderer's headless GPU acceptance test was rerun on current source through
Vulkan and OpenGL, both using llvmpipe. Both runs passed all pixel assertions in
perspective and parallel views for Material, Solid, Wireframe, Hidden Line,
X-ray and Monochrome; they also checked sky color, unchanged-scene reuse,
contact-shadow prepass reuse and section-line widths. Sixteen captures from each
backend were compared: Solid, Wireframe, Hidden Line and X-ray were pixel
identical, while Material and Monochrome differed slightly due to shading; the
maximum channel error was 39/255. Sky fixtures differed by at most 1/255. This is a backend
consistency check on a CPU software adapter, not physical-GPU or complete-window
visual acceptance. The current session could not open host X display `:0` or
start Xephyr, so the interactive screenshot replay could not be repeated here.
The independent Radeon 610M large-model run above remains the physical-GPU
evidence. Commands, adapters, image hashes and per-image comparison metrics are
in `verification/eframe-native-renderer-backends-current-2026-12-04.json`.

### Paired clean and incremental builds (2026-12-04)

Native and web builds used the same 589-file source snapshot (SHA-256
`ed5b20a703a820000c1ff5ce7576d6e103cd38a99a78f38bda2276824cbcb72e`), locked
offline dependencies, Rust/Cargo 1.100.0 and six build jobs. Each target used
its own initially empty target directory, then was rebuilt without source
changes. The optimized native Linux release took 222.92 s clean / 0.47 s
incremental, with peak RSS 963,548 / 86,536 KiB. Its executable is 44,946,792
bytes. The web release pipeline took 276.59 s clean / 66.11 s incremental,
with peak RSS 3,379,356 / 957,076 KiB; Cargo compile/link itself took 210.00 s /
0.42 s. The optimized WASM is 15,218,825 bytes (6,356,998 gzip), and the
packaged web ZIP is 7,968,750 bytes. Clean and incremental output hashes match
for both targets and match the binaries used in the runtime profiles above.

The web wall time includes wasm-bindgen, wasm-opt `-Oz` and ZIP packaging,
while native wall time ends after linking. These timings describe this Linux
host and toolchain only. The native executable and web ZIP are different
delivery formats, and this build comparison is between eframe targets rather
than a Bevy-versus-eframe rebuild. Full commands, measurements, artifact hashes
and raw `/usr/bin/time -v` logs are recorded in
`verification/eframe-paired-build-comparison-amdgpu-final-2026-12-04.json` and
the four `verification/eframe-build-{native,web}-{clean,incremental}-amdgpu-final-2026-12-04.log`
files.

### Current-source offline Rust gate (2026-12-04)

Formatting, workspace Clippy with warnings denied, and the eframe web/worker
WASM check passed. The offline Rust suites passed 1,212 tests: 842 in the math,
mesh, model, inference, tools, I/O, MCP, library and worker crates; 239 shared
application tests; 69 eframe host tests; 60 renderer tests; and 2 MCP stdio
integration tests. Seven manual checks were ignored. The three localhost TCP
integration tests could not run in this sandbox: both MCP live-bridge tests and
the eframe live-MCP host test fail at socket bind with `PermissionDenied`; the
other eframe tests pass when that one test is filtered. This is an environment
limit, not a successful live-MCP runtime check. The exact commands, counts and
limitation are recorded in
`verification/eframe-rust-gate-current-2026-12-04.json`.

The actual native release executable was separately exercised through its
headless `--mcp` stdio mode. It advertised 36 tools, drew and extruded a
rectangle, saved a native document, exported GLB and OBJ, then reopened the
document in a second eframe process and verified its six faces and empty undo
history. This verifies the eframe binary's MCP CLI integration without a window;
it does not replace the live TCP bridge check. Details and artifact hashes are
in `verification/eframe-native-mcp-cli-current-2026-12-04.json`.

### Shared action registry parity guard (2026-12-04)

The shared action enum now exposes its complete 47-action registry. Regression
tests verify every action has exactly one selection-availability entry and
exactly one command-search entry. This catches drift before native and browser
hosts ship an action that is missing from one of the shared command surfaces.
The existing toolbar invariant also verifies that all 31 tools appear exactly
once across the split toolbars, and each advertised keyboard shortcut selects
its matching tool through egui input. The focused checks pass:

```text
cargo test --locked --offline --profile portable -p rysmo_app --lib action_registry_tests
cargo test --locked --offline --profile portable -p rysmo_app --lib command_search::tests::covers_tools_and_shared_actions_and_rechecks_selection_before_execution
cargo test --locked --offline --profile portable -p rysmo_app --lib command_search::tests::covers_every_file_command_and_editor_panel_exactly_once
cargo test --locked --offline --profile portable -p rysmo_app --lib toolbar_tests::split_toolbars_keep_every_editor_tool_available_exactly_once
cargo test --locked --offline --profile portable -p rysmo_app --lib egui_host_tests::advertised_tool_shortcuts_route_to_the_matching_tool
```

Each focused command passed 1 test. The complete command-search module passes
7/7 tests. Its registry check now verifies all 31 tools, all 47 shared actions,
all 17 File commands and all 9 editor panels appear exactly once with the
expected categories and visible panel labels. These are shared app-layer checks;
native and browser hosts still require their separate UI and runtime acceptance
above.

### Native host action-surface parity audit (2026-12-05)

The legacy Bevy executable registers `rysmo_app::ui::plugin`, while the eframe
host calls the same `rysmo_app::ui::show` each frame. Both therefore use the
shared app menus, tool panels and `rysmo_ui::actions::Action` dispatch instead
of maintaining separate Bevy/eframe action lists. The 31-tool toolbar and
47-action registry invariants above cover the shared surfaces. This audit found
no host-specific missing editor command; remaining parity work is concentrated
in OS dialogs/device input and platform runtime/rendering validation rather than
duplicated menu wiring.

### Eframe dependency graph excludes Bevy (2026-12-05)

The locked normal dependency trees contain 495 nodes for native `rysmo_eframe`
and 387 nodes for its `wasm32-unknown-unknown` target; neither includes Bevy.
The `bevy-host` feature, Bevy source modules and vendored renderer integrations
have since been deleted. Reproduce the active dependency audit with
`cargo tree --locked --offline -p rysmo_eframe -e normal` and
`cargo tree --locked --offline -p rysmo_eframe --target wasm32-unknown-unknown -e normal`.
This verifies the shipped eframe dependency boundary. The command results are
recorded in `verification/eframe-bevy-free-dependency-audit-current-2026-12-05.json`.

### Current eframe input parity spot checks (2026-12-04)

The eframe pointer adapter preserves ordered move/button events, converts page
and point wheel units to shared camera-control lines, suppresses synthetic
mouse events while routing touch, blocks UI-captured clicks, and cancels a
viewport gesture if a later touch starts on editor UI. The shared egui keyboard
adapter also routes all advertised tool shortcuts and guards command chords
while text inputs have focus. These focused current-source runs passed:

```text
cargo test --locked --offline --profile portable -p rysmo_eframe --lib touch_tests
cargo test --locked --offline --profile portable -p rysmo_app --lib egui_host_tests
```

The eframe suite reports 26 passed and 1 manual benchmark ignored; the shared
keyboard suite reports 6 passed. These checks cover translated events and
shared input logic, not OS-specific mouse, pen or touch hardware behavior.

A current source audit found the only Rust `not implemented yet` marker in the
model was a viewless Move/Copy command rejecting text annotations. That guard
is intentional: screen-space label placement and attachment remapping require
the active view, supplied by `MoveWithText` and `CopyWithText`, which the editor
tools already use. The error now names those commands instead of implying a
missing editor feature. Verification passes: the model suite reports 373 passed
and 2 manual benchmarks ignored, the text module 35/35, tools 153/153, eframe
touch/pointer adapter 26 passed and 1 benchmark ignored, and shared egui keyboard
adapter 6/6. Commands:

```text
cargo test --locked --offline --profile portable -p rysmo_model --lib
cargo test --locked --offline --profile portable -p rysmo_tools --lib
cargo test --locked --offline --profile portable -p rysmo_eframe --lib touch_tests
cargo test --locked --offline --profile portable -p rysmo_app --lib egui_host_tests
```

A current release-WASM Chromium scenario then exercised the actual command
search UI: it selected all 31 tools by their exact visible names, checked the
live active-tool status after every selection, and confirmed the saved model was
unchanged. It passed in 6.28 seconds with no browser errors. The test, exact
WASM/ZIP hashes and screenshot are recorded in
`verification/eframe-web-command-search-tools-current-2026-12-04.json` and
`verification/eframe-web-command-search-tools-current-2026-12-04.png`.

A second current-WASM command-search scenario selected all geometry, invoked
Make Group from the search window, then used the same window for Undo and Redo.
Each saved document matched the expected original or grouped state exactly.
Both command-search scenarios passed together (2/2; 9.40 s); details and the
final viewport capture are in
`verification/eframe-web-command-search-actions-current-2026-12-04.json` and
`verification/eframe-web-command-search-actions-current-2026-12-04.png`.

The previous complete Chromium acceptance run passed 82 scenarios (0 failed,
0 skipped; 341.20 s) against WASM SHA-256
`9de69dfc5027962ad29b872a8de625ab803ecfd06f4b448c45fce1ff065004e6` with no
page or console errors. It includes both command-search scenarios and
synchronizes selection-modifier edits after Delete and Undo. The subsequent 83/83 run passed against the then-current WASM SHA-256
`0bab237026b6f633034baba6944cd6048fe1fe3b2509128fcb47423cd61fc942`; see
`verification/eframe-web-acceptance-current-build-2026-12-04.json`. The older
83-scenario Bloom run above remains an independent historical result.
Both runs use SwiftShader WebGL2 and do not replace physical-GPU or native UI
acceptance.

### WebGL atmosphere stratified-jitter experiment (2026-12-05)

A fixed 12-step view-ray integration was tested with one stratified offset per
pixel and temporal-filter frame. This reduced the measured high-frequency sky
residual from 2.5483 to 1.8040 and pixels above the 4/255 threshold from 6,699
to 4,826 in the established 360×140 crop. The sky still showed conspicuous
dotted bands, while the SwiftShader diagnostic fell to 14.8 FPS with a 66.6 ms
p95 frame interval. Reject this variant and keep the verified smooth WebGL
fallback; the native atmosphere path is unchanged. The targeted browser scenario
passed while opening a saved atmosphere-enabled project. Exact build/runtime
hashes and the capture are in
`verification/eframe-web-atmosphere-jitter-2026-12-05.json` and
`verification/eframe-web-atmosphere-jitter-2026-12-05.png`.

### Runtime validation host availability (2026-12-05)

The current validation host is Linux x86_64. It has no Android emulator or
attached ADB device, no Wine runtime for Windows smoke tests, and cannot run a
macOS application. Android ARM64, iOS ARM64, macOS ARM64 and both Windows target
checks remain compile-time evidence only; packaging, signing and interactive
runtime validation still need those operating systems or devices. The exact
host/tool probe is recorded in
`verification/eframe-runtime-host-availability-2026-12-05.json`.

After restoring the WebGL atmosphere fallback, the current release artifact
passed the targeted saved-project scenario (1/1) and the 13-member package
verifier. The project keeps its saved Atmosphere setting and opens with the
smooth procedural browser sky. WASM/ZIP hashes and the capture are recorded in
`verification/eframe-web-atmosphere-fallback-current-2026-12-05.json` and
`verification/eframe-web-atmosphere-fallback-current-2026-12-05.png`.

### Extracted renderer crate consumer smoke (2026-12-05)

`cargo package --locked --offline --allow-dirty -p rysmo_renderer` packaged 66
files and passed Cargo's isolated package build. Running the `offscreen`
example from the extracted archive, outside the Rysmo workspace, exposed a
sample winding error: it exited successfully but rendered only its background.
The example triangle now agrees with its +Z normal and prints adapter details.
The repackaged consumer ran on llvmpipe Vulkan and produced a visible 640×480
triangle image. The report includes the crate archive and image hashes:
`verification/eframe-renderer-package-offscreen-current-2026-12-05.json`; the
image is `verification/eframe-renderer-package-offscreen-current-2026-12-05.png`.
Cargo had warned that the locked transitive `pin-project-lite 0.2.17` release
was yanked. The lockfile now uses 0.2.19, and the renderer package rebuilds
without that warning.

### Paired builds and acceptance after lockfile cleanup (2026-12-05)

After replacing the yanked `pin-project-lite 0.2.17` lock with 0.2.19, a fresh
653-file source snapshot (`eb99ee7ab0ac9a607ab4f30d0192036bd277fa37950ee441a94a7d1cdcc3548d`)
was built with locked offline dependencies and six jobs. Native Linux release
build time was 254.48 s clean / 1.11 s incremental; the executable is
44,863,392 bytes. The browser pipeline was 336.41 s clean / 95.71 s
incremental, including wasm-bindgen, wasm-opt and ZIP packaging. The optimized
WASM is 15,218,286 bytes and the 13-file ZIP is 7,968,540 bytes. Clean and
incremental artifacts have identical hashes for each target.

The exact new WASM passed the complete serial Chromium suite (82 passed, 0
failed, 0 skipped); package verification passed. Current shared app, eframe host
and renderer unit suites passed 241, 71 and 60 tests respectively (3, 2 and 0
ignored). Commands, hashes, RSS and raw logs are in
`verification/eframe-paired-build-comparison-pin-project-lite-2026-12-05.json`.
The December 4 paired build measurements are historical and superseded for
build size/time. December 4 physical Radeon runtime and visual comparisons still
provide the hardware baseline, but their build-input hash predates this
lockfile and example-source snapshot; this sandbox currently exposes no
`/dev/dri` device for a fresh physical-GPU run.

### Pre-lazy-picking web runtime profile (2026-12-05)

The exact paired-build WASM was profiled in headless Chromium against the same
72,000-face / 144,000-edge fixture as the December 4 comparison. It displayed
84,751 model-coloured pixels at 1280×800. The model-open stage took 636.6 ms;
the first confirmed visible-model screenshot was at 4.85 s from navigation
(2.25 s after model installation). During 90 cursor samples, the editor updated
at 57.04 updates/s with a 16.8 ms median / 22.7 ms p95 interval. WebGL reported
ANGLE/AMD in its renderer string, while Chromium's GPU details identified
`SwANGLE` and `ANGLE_SWIFTSHADER`; this is classified as software WebGL, not a
physical-GPU result. The page had no errors. Allocated WASM linear memory was
413,270,016 bytes and JavaScript heap use was 3,721,886 bytes; Chromium process
RSS was unavailable in this sandbox. The screenshot and compact measurements
are in `verification/eframe-web-72k-runtime-current-pin-project-lite-2026-12-05.png`
and `.json`.

This task sandbox cannot reach an X display (`XOpenDisplayFailed`), and Xephyr
cannot start without a host display, so it could not capture an exact-snapshot
native interactive profile. The December 4 Radeon 610M native/browser runtime
comparison remains useful historical hardware evidence but predates the exact
December 5 build snapshot. Physical-GPU native/web performance and visual parity
must be remeasured on a host with an accessible display and GPU.

### Cross-target checks after lockfile cleanup (2026-12-05)

Locked offline compile checks against source snapshot
`eb99ee7ab0ac9a607ab4f30d0192036bd277fa37950ee441a94a7d1cdcc3548d` pass for
Android ARM64, iOS ARM64, macOS ARM64, Windows GNU x86_64 and Windows MSVC
x86_64. The report is
`verification/eframe-platform-cross-check-pin-project-lite-2026-12-05.json`.
These are compilation checks only: Android installation, iOS/macOS packaging
and runtime, and Windows runtime/dialog behavior still need their platforms or
devices. Windows resource-toolchain warnings remain documented in the report.

### Windows GUI and console host split; current snapshot (2026-12-05)

The Windows executable previously linked as a console-subsystem process, which
could show a console alongside the editor. The eframe binary now uses the Windows
GUI subsystem. Stdio MCP remains available through the existing `rysmo-mcp`
binary, and the Windows packaging script now includes `rysmo-mcp.exe` alongside
`rysmo.exe`. The rebuilt GNU PE artifacts confirm the intended subsystem values:
GUI (2) for the 73,381,034-byte editor, console (3) for the 31,330,340-byte MCP
server. The editor embeds all five project icon representations. Neither PE
imports a separately shipped MinGW runtime DLL. The main binary argument tests
pass 5/5; Windows GNU and MSVC target checks pass. Full MSVC linking, runtime,
dialogs and installer testing still require Windows. See
`verification/eframe-windows-gnu-current-pin-project-lite-2026-12-05.json` and
`verification/eframe-platform-cross-check-windows-subsystem-2026-12-05.json`.

The exact-source Linux/web clean and incremental build pair was rebuilt after this
Windows-specific source change. The optimized WASM is byte-identical to the
previous full 82-scenario acceptance artifact. The current native binary's
interactive runtime could not be recaptured because no X display is reachable in
this environment; the previous Radeon hardware profile remains historical. Current
artifact sizes, timings, hashes, memory and platform limits are in
`verification/eframe-paired-build-comparison-windows-subsystem-2026-12-05.json`.
Fresh five-target compile checks are recorded in
`verification/eframe-platform-cross-check-windows-subsystem-2026-12-05.json`.


### Identical saved-document browser comparison (2026-12-05)

Firefox 159 and Chromium 157 opened the exact same checked-in `.rysmo` box
fixture with an inset top face, at a 1280×800 CSS viewport. Both restored 7
faces / 16 edges and the saved camera (distance 4, yaw −0.9); the document stayed
clean and both screenshots visibly show the same geometry and editor layout.
Firefox used headless SWGL/WebGL and logged depth-texture/upload-stride warnings.
Chromium was requested to use SwiftShader but its actual GL string identifies
ANGLE/AMD Vulkan, so its result is hardware-backed; the report records the
observed renderer rather than treating the launch request as fact. This targeted
compatibility and visual sanity check does not claim screenshot pixel parity or
full Firefox acceptance. Fixture, browser-specific reports, screenshots and
hashes are in `verification/eframe-cross-browser-saved-fixture-current-2026-12-05.json`.

### Current large-file and picking measurements (2026-12-05)

The 17.16 MB independent-definition project loads in 355 ms median / 372 ms p95
in the native optimized development profile; a fresh-process single parse peaks
at 120,060 KiB RSS. A 52.17 MB project with six images peaks at 179,032 KiB.
On 4,000 shared instances, the latest cold tool-scene pick measures 3.24 ms
median / 3.38 ms p95; warm picking is 0.059 ms. A 4,000-independent-box stress
benchmark exposed eager construction of a full edge/face BVH for every mesh.
Deferring those trees until inference reaches a mesh reduced first-pick time from
17.91/18.90 ms median/p95 to 12.70/14.58 ms, while warm picks stayed near 0.06 ms.
Peak benchmark-process RSS fell from 51,112 to 41,712 KiB. Larger or more complex
unique-mesh scenes remain unmeasured. Commands, fixture hashes and scope caveats
are in
`verification/eframe-native-parser-load-current-2026-12-05.json`,
`verification/eframe-native-picking-current-2026-12-05.json`,
`verification/eframe-native-picking-unique-current-2026-12-05.json` and
`performance.md`. The changed index trees initialize lazily; regressions pass in
30 inference and 153 tools tests. The parser TODO now distinguishes measured
process RSS from unresolved allocator-level attribution and memory reduction.

### Exact-source native file and recovery regressions (2026-12-05)

The current source fingerprint `f464e37dd7c3b649e5341f46e451cc30186bd837c5d5cd3bd148bc595b1080a8` passes the serial native file-worker suite (12 passed, 1 manual benchmark ignored), native recovery suite (9 passed), and the combined file-path/portable-workspace selection (17 passed, 1 ignored). Coverage includes canceled and failed operations, edits during reads, background-tab completion, ordered saves, dirty-close waits, recovery flush/restore/discard, non-UTF-8 paths, and required export extensions. Commands and results are recorded in `verification/eframe-native-file-recovery-exact-current-2026-12-05.json`.

The file-worker tests exercise asynchronous model I/O without a window. The
previous `e259c534…` Linux binary passed portal-backed Xephyr GTK Open
selection/cancel and Save As flows. The latest source passes Open selection,
cancel and full-path Save As through the isolated Zenity fallback, including one
`.rysmo` suffix after the GTK filter. The active desktop portal path remains
unverified on this latest source. Current-source build/test evidence is in
`verification/eframe-native-file-picker-fix-exact-current-2026-12-05.json`.
Windows/macOS dialogs and runtime still require those platforms.

### Exact-source mobile and desktop cross-target compile checks (2026-12-05)

The current source fingerprint `1dfcac2f917ae261344df28e414c2b9802eb625e452ac6470001017ff96ed682` compiles the eframe editor for Android ARM64, iOS ARM64, macOS ARM64, Windows GNU x86_64 and Windows MSVC x86_64. The Android and iOS host packages also compile for their respective ARM64 targets. These seven checks include the latest file-picker suffix fix. They are compile-only evidence: packaging, installation and runtime/UI behavior on Apple and Windows platforms, and device runtime on Android/iOS remain unverified. Full command output and timings are in `verification/eframe-cross-target-picker-fix-exact-current-2026-12-05.log`; the machine-readable scope is in `verification/eframe-cross-target-picker-fix-exact-current-2026-12-05.json`.

### Exact-source native editor and renderer library tests (2026-12-05)

The current source input snapshot 1dfcac2f… passes 245 shared editor
library tests, 70 eframe host tests and 62 renderer tests. Three shared-editor
manual checks and two eframe manual GPU/benchmark checks are ignored. The one
localhost TCP MCP integration test is filtered because this sandbox denies
binding an ephemeral port; this does not cover that live network path. Full
command output and exact counts are in
verification/eframe-native-libraries-current-2026-12-05.log and the machine
readable report alongside it. The library suite exercises editor actions,
geometry tools, document/recovery workflows, input mapping, renderer contracts
and caches without opening a native window or creating a live GPU device.

### Exact-source Android packaging (2026-12-05)

The current source input fingerprint 1dfcac2f… builds a signed Android ARM64
debug APK with package ID cz.rysmo.editor, Android API 26 minimum / 35 target,
and a verified embedded native library. APK Signature Scheme v2 and v3 both
verify. The APK is 13,328,923 bytes. No attached device is available, and ADB
could not start its server in this sandbox, so installation and on-device
startup/input/rendering remain unverified. Artifact hashes, package metadata,
command and tool output are recorded in
verification/eframe-android-apk-exact-current-2026-12-05.json and its log.

### Exact-current-source web runtime profile (2026-12-05)

The current 1dfcac2f application inputs and exact WASM SHA-256
59de8d2ea3558830291bd986c267874dc5b56d73ecc98a8bd7b762b14f13633e were profiled
with the same 72,000-face / 144,000-edge fixture at 1280×800. The headless
Chromium/ANGLE SwiftShader run opened the model in 818 ms, allocated 413,270,016
bytes of WASM linear memory and used about 3.25 MB of JavaScript heap. Pointer
motion produced 55.64 editor updates/s (16.8 ms median, 33 ms p95). It reported
no page or console errors. This is a current-source browser fallback and memory
measurement, not a physical-GPU performance result; browser RSS and GPU timing
queries were unavailable. The older Radeon 610M native-Vulkan/browser-OpenGL
pair remains the physical-GPU comparison, with its source snapshot and
cross-backend caveats identified in
verification/eframe-native-web-runtime-platform-exact-current-2026-12-05.json.
Current web telemetry, screenshots, hashes and limits are in
verification/eframe-web-72k-runtime-picker-fix-exact-current-2026-12-05-summary.json.
