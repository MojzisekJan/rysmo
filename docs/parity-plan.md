# Modelling and documentation roadmap

The goal is to close useful gaps with established desktop modellers, not to clone
their services. Extensions, online asset stores and cloud collaboration are out of
scope. Keep the GUI English, support browser and desktop, preserve Undo/Redo and
cancellation, and avoid silently discarding unsupported interchange data. No CI.

This is an implementation plan, not a claim of complete feature parity. Check
existing code before introducing another version of a workflow. Live operations,
component attributes/connections, sheet layouts, terrain tools, solid operations
and PBR materials already exist. Scene animation and decorative spatial freehand
remain deferred by the user's earlier decision. Native Blender files are excluded.

## 1. File interchange

- [x] Implement KMZ export: package KML, COLLADA and textures, with explicit
  geographic placement, heading and altitude mode, and background preparation.
- [x] Verify KMZ browser preparation/download, edited coordinates, stale-result
  invalidation and unchanged document state, with independent ZIP/XML checks.
- [ ] Verify KMZ placement, axes and materials in an external geographic viewer
  and exercise desktop save dialogs. Browser and package checks do not establish
  geographic viewer compatibility.
- [x] Implement 3DS export with mesh splitting, materials, textures, explicit
  precision diagnostics and background preparation.
- [x] Independently read 3DS exports in Blender, checking geometry, UVs, winding,
  material binding, diffuse colours, opacity, images and a split large mesh.
- [x] Verify 3DS browser preparation/download, byte identity with native output,
  project switching and closing during preparation. Record actual worker closure.
- [ ] Exercise 3DS desktop save dialogs and additional destination applications.
- [x] Implement binary FBX static scenes with hierarchy, shared geometry variants,
  smooth corner normals, materials and local textures using a pinned MIT writer.
- [x] Check FBX transforms, UVs, materials and sharing with independent readers.
- [x] Verify FBX browser downloads, format/project switching, stale edit results,
  actual worker cancellation and release payload costs. See
  [FBX verification](verification/fbx-export-2026-11-23.json).
- [ ] Exercise FBX desktop save dialogs and actual destination applications.
- [ ] DWG: assess a distributable, GPL-compatible implementation before promising
  support. Keep DXF as the existing open CAD route in the meantime.
  Initial FBX/DWG candidates and acceptance gates are recorded in
  [interchange feasibility](interchange-feasibility.md).
- [ ] Improve OBJ/MTL companion loading, COLLADA import and CAD entity coverage
  based on representative real files. Never infer compatibility from extensions.
- [ ] Define a useful two-sided material policy for COLLADA/KMZ. Current output
  includes front materials; independent back-side textures are not exported.
- [ ] Assess useful IFC/BIM exchange, including element identity, units and
  properties, rather than claiming BIM support for an unlabelled triangle mesh.
- [ ] SKP: validate actual exports in the target application on Windows/macOS.
  Extend annotations, scene overrides and independent front/back UVs. Retain
  conversion warnings and regression fixtures for every added capability.

## 2. Components and modelling

- [ ] Audit built-in tools against real modelling tasks, including inference locks,
  precise numeric entry, nested editing, mirrored components and cancellation.
- [x] Add direct selected-instance parameter editing with automatic uniqueness,
  shared-edit scope, resize-handle scope and stale-selection protection.
- [x] Fit architectural components to in-plane rotated rectangles and attach
  windows/doors to rectangular hosts with validated live single-face openings.
  Checks and limits are in [component verification](verification/parametric-instances-2026-11-23.json).
- [ ] Include these component workflows in the next full release build and manual
  desktop/browser validation; current GUI event checks are headless.
- [ ] Extend existing component parameters/attributes with safe expressions
  and dimension constraints where useful. This is not a promise
  to execute another application's component scripts or formulas unchanged.
- [ ] Improve attached components/openings and regeneration diagnostics without
  overwriting manual edits. Cover shared definitions and Undo/Redo.
- [ ] Expand solid-operation capacity using measured real models and algorithmic
  improvements, while retaining validated topology and atomic failures.
- [ ] Compare terrain/surface operations with architecture workflows and close
  concrete gaps supported by examples and topology tests.

## 3. Drawings

- [ ] Extend the existing sheets workflow with direct viewport manipulation,
  alignment/snapping and reusable page/title-block templates.
- [ ] Add useful paper-space drawing and annotation tools, explicit dimension
  association and predictable updates after model/scene changes.
- [ ] Validate exported multi-page PDF/SVG at physical scale with representative
  architectural plans, sections and details. Keep raster/vector limits visible.

## 4. Rendering, performance and release quality

- [ ] Audit existing renderer settings before adding overlapping controls. Add
  useful missing material/environment controls that work on supported targets.
- [ ] Reduce large-selection, move-preview and cold-picking latency using the
  existing measured cases. Measure peak memory and load/save costs on real files.
- [ ] Exercise complete workflows on Linux, Windows, macOS and web. Record actual
  validation boundaries instead of treating build success as GUI verification.

For each item, require an accessible GUI workflow, meaningful headless tests,
relevant native/web checks and documented format/scale limits before marking it
complete. Batch related changes before expensive release builds.
