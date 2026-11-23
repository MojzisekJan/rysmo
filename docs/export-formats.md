# Model exports

Use **File → Export** or search for an export command. Export includes visible model geometry, including transformed component occurrences and generated curved surfaces. Hidden objects and objects on hidden tags are omitted. Keep a `.rysmo` file to retain editable model data.

| Format | Contents | Limitations |
| --- | --- | --- |
| OBJ + MTL | Geometry and materials | Separate companion files |
| glTF (.glb) | Geometry, materials and textures | Mesh representation |
| COLLADA (.dae) | Triangulated faces, loose edges, colours, UV coordinates and textures | World-space meshes with flat face normals; no editable component hierarchy, annotations or scenes |
| KMZ (.kmz) | KML geographic placement, COLLADA geometry and textures in one archive | Same model limits as COLLADA; geographic viewers may omit loose lines |
| 3DS (.3ds) | Visible triangle meshes, front materials, opacity, UVs and companion PNG/JPEG textures | Legacy 32-bit precision, flat shading, generated names and flattened hierarchy; no loose lines |
| FBX (.fbx) | Binary 7.4 static scenes with hierarchy, shared meshes, corner normals, UVs, diffuse materials and PNG/JPEG companions | Linear transforms baked into mesh variants; no animation, rigging or independent back-side paint |
| DXF (.dxf) | Triangulated 3D faces, loose lines and face colours | No textures, annotations or CAD solids |
| STL (.stl) | Binary triangles in millimetres | No colours, one mesh |
| 3MF (.3mf) | Triangles in millimetres, one object per group or component | No colours or textures |

COLLADA uses version 1.4.1, metres and Y-up coordinates. Names encode spaces and punctuation as `_uXXXX_` to meet the format's XML naming rules. Desktop export writes texture images beside the DAE file. A textured web export downloads one ZIP containing the DAE file and its images. Extract them into the same folder before importing. An untextured web export downloads the DAE file directly.

DXF uses the ASCII DXF 2004 format, metres and Z-up coordinates. Faces are `3DFACE` entities, with internal triangulation edges marked invisible. Loose edges are `LINE` entities. Each component occurrence gets a separate layer. Importers that show all mesh edges may still display triangle diagonals.

STL and 3MF are for 3D printing and keep Z up. Before export, Rysmo checks that every object is closed: each edge between exactly two faces that face the same way, and no part inside out. Problems are listed and the edges marked in red; you can still export.

File > Export > KMZ opens placement controls for the model origin: WGS84 longitude
and latitude, altitude in metres, and heading clockwise from true north to the
model's green (+Y) axis. Choose altitude above terrain, altitude above sea level or
clamp the origin to terrain. Clamping ignores the altitude field. The default zero
coordinates are on the equator at the Greenwich meridian; enter the actual site.
Prepare export, then Save KMZ. Preparation uses a desktop background thread or an
isolated browser WASM worker. Closing the window discards a pending result and
terminates the browser worker. Changing the document, model name or placement
invalidates prepared bytes. Browser document serialization and result transfer
still run on the main thread. These are export settings for the session and do not geolocate the native project
or change its Save destination. The archive includes `doc.kml`, `model.dae` and all
referenced texture images, using local relative paths and no network services.
Geometry remains in metres with the COLLADA Y-up declaration. Annotation, scene,
advanced material and editable hierarchy data have the same limits as COLLADA.
Only front-side face materials are exported; a distinct back-side texture is not
included unless used by another exported front-side material.
The archive uses ZIP storage without compression. Acceptance in external geographic
viewers still needs validation; passing internal tests is not proof of that.

File > Export > 3D Studio prepares static 3DS meshes. Review conversion warnings,
then save. Coordinates are in metres, Z up, with master scale 1. The format does
not reliably identify physical units; choose metres in the receiving importer.
Positions and UVs are 32-bit floats. Conversion errors above 0.000001 metre or UV
unit produce a precision warning. Non-finite/out-of-range values or rounding that
collapses/reverses a triangle fail the entire export. Recenter distant geometry
or choose a modern format when precision matters.

Meshes split automatically before exceeding 65,535 vertices or faces. Equal
position/UV pairs share vertices within each mesh, while UV seams remain separate.
Front winding accounts for mirrored occurrences. Components are flattened into
world-space meshes. Object and material names use unique short ASCII identifiers;
image names use generated 8.3 filenames. Native names and component relationships
remain in `.rysmo`, not this interchange representation.

3DS retains front diffuse colours, colour textures and opacity rounded to one
percent. Unpainted faces use the warm default front colour; untinted textures use
white diffuse colour. It exports flat shading;
smooth normals, independent back materials, PBR maps, emissive lighting, loose
lines, annotations, guides, scenes, section display and editing recipes are not
preserved. Geometry uses the same visibility/evaluated surfaces as COLLADA.

Untextured output saves a `.3ds` file. Textured output saves a ZIP containing
`model.3ds` and all referenced PNG/JPEG images on every target. Extract each bundle
into its own folder before importing; texture support depends on the receiving
application. Preparation uses a desktop thread or an isolated browser worker.
Changing the document invalidates prepared bytes; closing the window discards the
pending result and terminates the browser worker. Native encoding may finish in
the background after closing. Browser document serialization/result transfer still
use the UI thread. Export does not change the native Save destination or Undo.

File > Export > FBX prepares a binary 7.4 scene in metres with Y up. Positions,
UVs and normals use 64-bit values. Visible component occurrences retain their
hierarchy and Unicode names. Rotations, scales, shear and reflections are baked
into mesh variants; nodes retain only relative translations. Translated copies
with the same linear transform and inherited paint share geometry. Different
transform or paint variants need separate meshes. Front winding and explicit
smooth corner normals survive this conversion. Faces with holes are triangulated.

Diffuse colours and opacity are retained. Untinted opaque PNG/JPEG textures keep
their source bytes. Where needed, colour tint in linear light and material opacity
are baked into companion PNGs, without changing native images. Texture alpha is
retained. Advanced material maps, emissive lighting and alpha-cutoff settings are
not included. Independent back-side paint, loose edges, guides, annotations,
cameras, saved scenes, section display, animation, rigging, custom attributes and
editable modelling recipes are omitted with conversion warnings where applicable.

Preparation runs in a desktop thread or isolated browser worker. Review warnings,
then save a .fbx file, or a ZIP containing model.fbx and referenced textures.
Extract a textured bundle into its own folder before importing. Document changes
invalidate prepared output. Closing the dialog discards pending output and stops
the browser worker; native encoding may finish in the background. Export leaves
the project save path and Undo history unchanged. FBX import is not implemented.
Stored geometry is limited to two million triangles. Texture baking is limited
to 16,777,216 pixels per image and 33,554,432 pixels across baked variants.

DWG export is not implemented. Renaming another export does not produce DWG.

The COLLADA output was checked against the [Khronos 1.4.1 schema](https://www.khronos.org/files/collada_schema_1_4_1.xsd). DXF face records follow the [Autodesk 3DFACE reference](https://help.autodesk.com/cloudhelp/2024/ENU/AutoCAD-DXF/files/GUID-747865D5-51F0-45F2-BEFE-9572DBC5B151.htm).
KMZ packaging and placement follow the [KML model reference](https://developers.google.com/kml/documentation/models)
and [KMZ archive guidance](https://developers.google.com/kml/documentation/kmzarchives).
Local checks and their remaining validation boundary are recorded in
[KMZ verification](verification/kmz-export-2026-11-23.json).
3DS chunk layout follows public format descriptions and was compared with
[Assimp's maintained reader/writer](https://github.com/assimp/assimp/tree/master/code/AssetLib/3DS).
No Assimp library is bundled in Rysmo.
Independent Blender reads of textured, shared-component, multi-material/opacity
and 144,000-triangle inputs are recorded in
[3DS verification](verification/3ds-export-2026-11-23.json). Blender is a development
check, not a runtime dependency. This does not establish acceptance by every 3DS
reader or by any Autodesk application.

FBX uses the MIT-licensed fbxcel 0.9.0 binary writer without its tree/reader
features. Rysmo builds the scene graph and material connections. Manual independent
checks use Blender's FBX importer and ufbx in strict mode. These development tools
are not runtime dependencies. Their procedures and observed results are recorded
in [FBX verification](verification/fbx-export-2026-11-23.json). Acceptance by every
FBX reader, including Autodesk applications, is not established by these checks.
