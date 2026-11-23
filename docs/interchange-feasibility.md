# Further interchange work, 2026-11-23

FBX static-scene export now uses the pinned fbxcel 0.9.0 writer. DWG remains
an implementation candidate. Browser and desktop must retain
the same supported content and conversion warnings. Do not add a network service
or require a proprietary modeller to process a user's files.

## FBX

[fbxcel 0.9.0](https://docs.rs/fbxcel/0.9.0/fbxcel/writer/index.html) supplies a
low-level binary writer for FBX 7.4/7.5. Its
[manifest](https://github.com/lo48576/fbxcel/blob/develop/Cargo.toml) declares
MIT OR Apache-2.0 and passive maintenance. Its
[README](https://github.com/lo48576/fbxcel/blob/develop/README.md) explicitly says
that interpreting scene content is the caller's responsibility. A binary writer
alone does not provide a correct scene exporter.

The implemented FBX exporter covers: explicit axis/unit metadata,
triangles, vertex normals, per-corner UVs, face material assignments, diffuse
colour/opacity, local texture companions and deterministic object connections.
Evaluate shared geometry and hierarchy separately from the flattened exchange
path. Preserve reflection winding and nonuniform transforms. Omit unsupported
animation, rigging and advanced material semantics with diagnostics.

The exporter runs in the isolated conversion worker. Measure release payload,
compressed output, export time and memory before extending its scope. Its mandatory
`libflate` dependency is a cost to measure, not a reason to assume the whole
library is free in a browser. Pin a version and retain the chosen license/notices
if adopted. Native Autodesk SDK integration is not needed for this candidate.

Use an independent reader such as [ufbx](https://github.com/ufbx/ufbx) for static
scene assertions, plus Blender's FBX importer and at least one actual destination
application. ufbx is a reader, not the proposed writer. Its
[license](https://github.com/ufbx/ufbx/blob/master/LICENSE) offers MIT or Unlicense.
Test hierarchy, exact world-space bounds, UV seams, material binding and texture
resolution, rather than checking only the FBX header.

## DWG

[GNU LibreDWG](https://www.gnu.org/software/libredwg/) is a C implementation
licensed GPL-3.0-or-later. Its license is in the same family as Rysmo's; the
technical integration and format coverage still need evaluation. The published
[0.13.4 manual](https://www.gnu.org/software/libredwg/manual/LibreDWG.html)
recommends R2000 when writing. Do not infer modern DWG write coverage from its
broader read coverage or from development-branch release notes.

Start with the existing DXF content: 3D faces, linework, layers, colours and units.
Evaluate a pinned LibreDWG build against that content, with independent CAD reads
and import back into the existing DXF pipeline where possible. Define supported
DWG versions and entities explicitly. Do not promise editable ACIS solids merely
because triangulated faces can be written.

A native command-line converter can demonstrate format coverage, but it is not
the complete feature when most users run the browser build. Evaluate an isolated
WASM build, cancellation, memory budgets and cross-platform packaging first.
Keep C/FFI concerns outside the safe Rust model code. Measure payload and startup
cost, and provide required source/notices for any distributed converter.
DXF remains the implemented CAD exchange route until these checks pass.

## Next acceptance gates

1. Extend FBX destination-application coverage beyond the independent development readers.
2. Worker/browser cost measurements and native/web exports from identical input.
3. Pinned LibreDWG prototype, supported entity/version matrix and real CAD checks.
4. Accessible GUI, cancellation/stale-result guards and documented limitations.

Existing KMZ/3DS development is tracked in [the roadmap](parity-plan.md) and
[export capabilities](export-formats.md). Neither assessment is a reason to mark
an exporter implemented before its files pass these gates.
