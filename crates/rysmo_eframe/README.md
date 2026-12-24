# Rysmo desktop and web editor

This is Rysmo's primary native and web application. It runs the shared
`rysmo_app::EditorApp` with the standalone renderer. Remaining migration work and
platform limits are tracked in [the migration plan](../../docs/eframe-migration.md).

## Run

From the repository root:

```sh
cargo run --locked --profile portable -p rysmo_eframe -- model.rysmo
```

Omit the model argument to start with an empty document. The left button drives
the active tool, middle drag orbits, Shift+middle drag pans, and the wheel zooms
towards the cursor. Camera tools and controls use the shared input implementation.
The renderer sleeps after temporal refinement converges.

Desktop builds include Vulkan, GLES, Metal and DX12 `wgpu` backends. Set
`WGPU_BACKEND=gl` to select GLES explicitly; this can provide a native X11
surface in environments where Vulkan presentation requires unavailable DRI3.
The isolated Xephyr UI checks use llvmpipe. A separate 72,000-face replay has
also been measured on the AMD Radeon 610M through native Vulkan; both results
and their different scopes are documented in the migration plan.

On native desktop, `--mcp [model.rysmo]` runs the same headless stdio MCP editor
as the main Rysmo binary. `--mcp-port PORT` (or `RYSMO_MCP_PORT`) starts the
authenticated live MCP bridge; requests run on the editor thread, and MCP document
changes appear in the open window as undoable edits. The native release binary's
headless `--mcp` path has a tested draw, save, export and reopen workflow; see the
[verification record](../../docs/verification/eframe-native-mcp-cli-current-2026-12-04.json).

For a browser preview (WebGPU when available, with WebGL2 fallback):

```sh
./scripts/build-eframe-web.sh web-release
python3 scripts/serve-web.py target/eframe-web --port 8125
```

Open http://localhost:8125 in a compatible browser; a hardware GPU is recommended
for larger models. eframe's wgpu setup compiles WebGL2 as its fallback when WebGPU is unavailable. The GL
renderer now packs scene tables into an integer texture and has a cube-shadow
fallback for WebGL2's lack of storage buffers and cube arrays. It passes an llvmpipe
multi-mode render check under wgpu's WebGL2 downlevel limits. The current optimized
WASM package passed all 80 serial Chromium acceptance scenarios on SwiftShader;
a separate 72,000-face runtime and visual comparison ran on Radeon 610M through
WebGL2/ANGLE. Other browsers and GPU vendors remain open. See the
[migration status](../../docs/eframe-migration.md) for evidence and remaining work.
The script requires a wasm-bindgen CLI matching Cargo.lock. It
builds the editor and isolated conversion worker into `target/eframe-web`, the
web distribution used by the Pages deploy script.

## Shared workflows

Ordered pointer and keyboard events drive the existing modelling and application
tools, selection, clipboard commands, camera controls and undo/redo. Shared overlays
draw tool previews, annotations and application tool handles. Native open/save jobs
use the existing background service, with close decisions revalidated after work
completes. Browser persistence, autosave and conversion jobs use the existing
browser runtime and worker. The 80-scenario browser acceptance exercises save/open,
tabs, dirty guards, recovery, imports, exports, tools, settings, touch and rendering;
native workflows have targeted Linux replays, with other desktop and mobile OS
runtime coverage still open.

The native Rysmo application can replay the workflow script's core syntax through
egui events. Set `RYSMO_INPUT_SCRIPT` to a text file with `wait`, wall-clock `pause`,
`move`, `sample` (move and log one frame), `click`,
`drag`, `wheel x y lines`, `press`/`release`, `touch`, `swipe`, `key`/`hold`/`unhold`, `type`,
`save`, `shot`, `log`, `close` and `exit` commands. For example:

```sh
RYSMO_INPUT_SCRIPT=/tmp/workflow.txt cargo run --locked --profile portable \
  -p rysmo_eframe -- model.rysmo
```

`shot path.png` captures the application viewport. `save path.rysmo` writes a
document snapshot; it does not mark the active document clean. Use Ctrl+S in the
script to exercise the native save path. Input replay replaces physical input while
it runs. Parser tests pass, and interactive desktop replays have verified Rectangle
creation, a typed 1 m Push/Pull extrusion, Undo/Redo, Ctrl+S and clean exit. The
Rectangle workflow is recorded in
`docs/verification/eframe-native-workflow-2026-11-29.json` and its PNG. The
Push/Pull replay, screenshot and structured result are in
`docs/verification/eframe-native-pushpull-2026-12-03.txt`, `.png` and `.json`. Native/browser camera orbit, wheel zoom and document round-trip
evidence is in `docs/verification/eframe-camera-orbit-parity-2026-12-03.json`. The native
window-close guard replay is in `docs/verification/eframe-native-close-guard-2026-12-03.json`. Screenshot
runs use the 1280×800 default, `RYSMO_WINDOW_SIZE=WIDTHxHEIGHT`, and
`RYSMO_COMPACT_PREVIEW` sizing rules. `RYSMO_SCREENSHOT=path.png` works as an alias
for `RYSMO_EFRAME_SCREENSHOT=path.png`.

A native X.Org replay also verifies Space-to-Select, object Copy/Paste, placement,
Undo/Redo, save, and reopen of the resulting two-face model. Its input scripts,
saved model, screenshot, runtime details and limits are in
`docs/verification/eframe-native-copy-paste-2026-12-03.*`.

## Renderer and remaining limits

`rysmo_renderer` has no editor dependencies. The host converts model coordinates
from metres to 32 renderer units and compensates perspective field of view to
match picking. The adapter supports nested and mirrored instances, evaluated
meshes, smooth normals, UVs, material tint/opacity and PBR textures.

The host diffs converted scenes before syncing them to the retained renderer:
unchanged materials and lights are retained, changed or removed objects are updated
individually, and unchanged effective meshes and smooth normals are reused across
document revisions. Converted materials and textures are reused
until the paint changes. Per-occurrence transforms, clipping and overlay generation
still run after content changes. Scene conversion has limits of
two million triangles and a bounded texture budget. Saved cameras, parallel
projection, roll and topology edges are connected.

Atmosphere adds a renderer-lifetime multiple-scattering lookup to the existing
single-scattering sky model; varied camera views and models still need review. The infinite ground receives cascaded sun shadows. With Sun or Studio
lighting, saved HDR, PNG and JPEG panoramas feed
the renderer's environment lighting and optional background, decoded once per
document revision and downscaled to 2048 px wide. Studio mode uses Neutral and Warm
analytic light maps as a linear panorama; the renderer generates its own diffuse and
specular filters. A same-model viewport check confirms camera framing and axis construction. The renderer
shader treats vertex colors as linear light, matching the adapter. Paired native
Vulkan/RADV and browser WebGL2 screenshots on Radeon 610M match model silhouettes
(IoU 0.999807) and have 0.021/255 mean channel error in the scene core. Broader
sky/color and multi-scene visual review remains open. Section intersection lines,
hatch lines, section-plane glyphs and persistent guide geometry are connected;
targeted renderer assertions cover section widths and guide occlusion, while full
editor-scene visual review remains open. Scene animations are deferred by scope.
Hidden Line draws background-colored faces, uses a depth prepass for occlusion and
draws topology edges. Browser acceptance and current native Vulkan/OpenGL renderer
checks cover this mode; representative-scene visual review remains open. A historical renderer capture is recorded in
`docs/verification/eframe-shared-editor-2026-11-23.json`. Profiles and edge colors
are mapped by the adapter but need visual acceptance. X-ray uses the default
front/back face colours and model opacity, drawing through faces without depth
occlusion; native renderer tests and browser views have both been checked. Monochrome skips material
and texture uploads and uses light front-face and blue-gray back-face colors with Flat
or Sun/Studio lighting; native renderer tests and browser views have both been checked.
The adapter draws independent front/back materials, hidden and softened edges, and
emissive paint with area-weighted point lights. PBR `Shaded` mode follows the selected
Sun/Studio lighting. Regression tests and targeted captures cover these paths, but
representative scenes and other physical GPU vendors still need review. Controls
alone do not prove that renderer behavior is correct. WebGL2 storage-buffer and cube-array limitations now have
renderer fallbacks, validated on llvmpipe with downlevel limits and an actual
headless Chromium startup. Local reflection probes also render through the 2D-array
fallback. WebGL contact shadows now use a separate cached depth prepass and pass the
llvmpipe GL renderer check; Chromium/SwiftShader image comparison and other GL driver
reviews remain open.

The paired clean eframe release measurements are recorded in
`docs/verification/eframe-paired-build-comparison-amdgpu-final-2026-12-04.json`:
the native binary is 44,946,792 bytes, the optimized WebAssembly module is
15,218,825 bytes (6,356,998 gzip), and the runtime ZIP is 7,968,750 bytes. The
same 72,000-face model and pointer path on Radeon 610M measured native Vulkan
frame intervals at 16.65 ms median / 17.08 ms p95, and browser WebGL2 editor
updates at 16.7 ms median / 19.8 ms p95. Native process peak RSS was 416,064
KiB; browser WASM linear memory capacity was 413,270,016 bytes and JS heap was
3,715,048 bytes (browser process RSS was unavailable). A 72,000-triangle headless llvmpipe Vulkan diagnostic measured
64.72 ms median render-and-wait, 0.388 ms median CPU encoding and 538,560 KiB process
RSS; it excludes the application UI and does not predict hardware GPU performance.
An earlier interactive AMD Radeon 610M/Vulkan smoke used an empty model and one
rectangle, so its six workflow samples are superseded by the paired 72,000-face
profile above. The browser profile does not expose process RSS or GPU timestamp
queries, and first-visible startup is a polling upper bound. The llvmpipe run and its limits are in
`docs/verification/eframe-renderer-frame-benchmark-2026-11-29.json`; the native GPU
workflow and saved screenshot are in `docs/verification/eframe-native-workflow-2026-11-29.json`
and its PNG.
