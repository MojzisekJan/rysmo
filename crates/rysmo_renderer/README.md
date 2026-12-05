# Rysmo renderer

A retained wgpu renderer extracted from Heron Brush, with local scene, material,
camera and settings contracts. The host owns the wgpu device and queue. It sends
SceneSink updates, renders into an offscreen texture, and presents that texture
through its own UI. No dependency on either editor, Bevy or eframe is required.

SOURCE.json records the source revision and SHA-256 of the copied files before
adaptation. This is an independent snapshot; building it never reads a sibling
Heron Brush checkout. GPU backends are selected by the host through wgpu features.
The initial coordinate convention is Z up and 32 render units per metre. Hosts
must convert their model positions, camera and distance settings consistently.

The native/WebGPU path uses vertex-stage storage buffers. The GL compatibility
variant packs shader records into a data texture and has been exercised under
WebGL2 downlevel limits on llvmpipe. Hardware browser drivers still need runtime
validation. Call `check_support` and report unsupported adapters clearly.
Compilation checks, native GPU readback and browser runtime checks are tracked
separately.

See LICENSE, NOTICE.md and assets/README.md for source and LUT attribution.

The public API includes `SceneSink`, `ObjectKey`, `ObjectState`, `Material`,
`Camera3d`, `RenderSettings` and `Renderer`. See the eframe host's adapter and
render callback for a complete integration. `Image::new` validates pixel lengths;
`ImageSource` allows host-provided lazy decoding without asset-system dependencies.
Call `check_support` before creating renderer resources.

For a small native host that does not need a window, run the public-API example:

```sh
cargo run --locked -p rysmo_renderer --example offscreen -- output.png
```

It creates a wgpu device, uploads one triangle through `SceneSink`, renders to the
crate-owned output texture, and saves a PNG. A windowed host can present
`Renderer::output_view()` in its own UI; `present::Blitter` is available when a
copy into the host's render pass is preferable.

CPU tests and the opt-in GPU readback test:

```sh
cargo test --locked --profile portable -p rysmo_renderer --lib
cargo test --locked --profile portable -p rysmo_renderer --test headless -- --ignored --nocapture
cargo test --locked --profile portable -p rysmo_renderer --test headless gpu_frame_benchmark_large_flat_scene -- --ignored --nocapture --test-threads=1
```

The GPU test requires a working native adapter and can take considerably longer
on software devices. It verifies Material, Solid and Wireframe rendering and a
selection-only update without geometry upload. The package has its own Cargo
metadata and can be archived with `cargo package -p rysmo_renderer --allow-dirty`.
The timing check reports CPU encoding/submission, blocking render completion, optional
GPU timestamps and process RSS for a generated 72,000-triangle flat scene. Software
adapter times and RSS are diagnostic baselines, not substitutes for hardware results
or a host-to-host comparison.

For startup diagnostics, set `RYSMO_RENDERER_EMPTY_SCENE=1` to omit geometry and
`RYSMO_RENDERER_NO_FRAME_TIMING=1` to avoid timestamp-query setup. `FrameStats` also
reports target creation, frame setup and command-recording CPU durations. The first
command recording can trigger lazy driver work; compare it separately from warmed
frames and do not interpret it as steady-state frame cost.
