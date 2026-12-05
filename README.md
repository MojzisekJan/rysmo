# Rysmo

![Rysmo](docs/screenshot.png)

A 3D modeller for architecture: buildings, rooms and furniture drawn to exact sizes.
Draw on the model, push and pull faces, and type exact sizes as you go. Runs on desktop and in the browser.
Written in Rust with eframe, egui and a standalone wgpu renderer.

The eframe application uses a standalone [wgpu renderer](crates/rysmo_renderer/README.md).
The [migration plan](docs/eframe-migration.md) tracks remaining port work.

**[Open the editor in your browser](https://mojzisekjan.github.io/rysmo/editor/)**

Recent editor additions include [SKP interchange](docs/skp-support.md), OBJ/GLB/DXF import, portable component collections,
editable windows/doors/stairs, scaled SVG/PDF drawings, photo perspective matching,
material surface controls and nested solid operations. Editable workflows add live
operations, component connections and attributes, section hatching, document tabs
and multi-viewport drawing sheets. See [editable workflows](docs/editable-workflows.md) and
[editor workflows and limits](docs/editor-expansion.md).
Model export formats, including FBX static scenes, KMZ geographic packages and legacy 3DS, are listed in
[model exports](docs/export-formats.md). Planned improvements are tracked in the
[modelling and documentation roadmap](docs/parity-plan.md).

## Run the desktop editor

Requires Rust 1.97.1 or newer. From the repository root, build and launch the editor:

```sh
cargo run --locked -p rysmo_eframe --release -- model.rysmo
```

Omit `model.rysmo` to start with an empty document. On Linux, launch the built
application again with `./target/release/rysmo`.

Build, verification and Rust review conventions are in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE) and [NOTICE.md](NOTICE.md).
