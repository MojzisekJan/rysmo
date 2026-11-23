"""Manual independent reader check for export_exchange output, without CI.

Run with Blender and an installed io_scene_fbx importer:
blender --background --factory-startup --python-exit-code 1 --python scripts/verify-fbx-blender.py -- output-directory
Compares the FBX importer result with the separate COLLADA export, not a screenshot.
"""
import collections
import hashlib
import json
import pathlib
import sys
import xml.etree.ElementTree as ET

import addon_utils
import bpy

if addon_utils.enable("io_scene_fbx", default_set=False) is None:
    raise RuntimeError("Install Blender's io_scene_fbx importer before running this manual check.")
directory = pathlib.Path(sys.argv[sys.argv.index("--") + 1]).resolve()
bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.delete(use_global=False)
for material in list(bpy.data.materials):
    bpy.data.materials.remove(material)
result = bpy.ops.import_scene.fbx(
    filepath=str(directory / "model.fbx"), use_image_search=False, use_custom_normals=True,
)
assert result == {"FINISHED"}, result
meshes = [obj for obj in bpy.context.scene.objects if obj.type == "MESH"]
assert meshes, "The verification fixture must contain visible triangles."
assert all(len(face.vertices) == 3 for obj in meshes for face in obj.data.polygons)
assert all(obj.data.uv_layers.active is not None for obj in meshes)
ns = {"c": "http://www.collada.org/2005/11/COLLADASchema"}
dae = ET.parse(directory / "model.dae")


def bounds(points):
    return [
        [min(point[axis] for point in points) for axis in range(3)],
        [max(point[axis] for point in points) for axis in range(3)],
    ]


def signature(corners):
    # Compare cyclic rotations while preserving face winding and UV seams.
    # Blender applies the Y-up conversion in float32. At hundreds of metres,
    # its rotation introduces errors above 0.00001 metre; ufbx also checks f64 bounds.
    corners = [tuple(round(float(value), 4) for value in corner) for corner in corners]
    return min(tuple(corners[i:] + corners[:i]) for i in range(3))


triangles = dae.findall(".//c:triangles", ns)
symbols = sorted(
    {node.attrib["material"] for node in triangles},
    key=lambda name: -1 if name == "m-default" else int(name.removeprefix("m-")),
)
def xml_name(name):
    return "".join(c if (c.isascii() and (c.isalpha() or c == "_" or (i > 0 and (c.isdigit() or c in "-.")))) else f"_u{ord(c):04X}_" for i, c in enumerate(name)) or "Unnamed"

materials = {
    symbol: dae.find(f"c:library_materials/c:material[@id='{symbol}']", ns).attrib["name"]
    for symbol in symbols
}
expected = collections.Counter()
expected_points = []
for geometry in dae.findall("c:library_geometries/c:geometry", ns):
    sources = {
        node.attrib["id"]: list(map(float, node.find("c:float_array", ns).text.split()))
        for node in geometry.findall("c:mesh/c:source", ns)
    }
    for node in geometry.findall("c:mesh/c:triangles", ns):
        uv_source = next(
            item.attrib["source"][1:] for item in node.findall("c:input", ns)
            if item.attrib["semantic"] == "TEXCOORD"
        )
        positions = next(values for name, values in sources.items() if name.endswith("-positions"))
        uvs = sources[uv_source]
        indices = list(map(int, node.find("c:p", ns).text.split()))
        assert len(indices) == int(node.attrib["count"]) * 9
        for start in range(0, len(indices), 9):
            corners = []
            for i in range(start, start + 9, 3):
                p, uv = indices[i] * 3, indices[i + 2] * 2
                point = (positions[p], -positions[p + 2], positions[p + 1])
                expected_points.append(point)
                corners.append((*point, uvs[uv], uvs[uv + 1]))
            expected[(materials[node.attrib["material"]], signature(corners))] += 1

actual = collections.Counter()
actual_points = []
for obj in meshes:
    uv_data = obj.data.uv_layers.active.data
    for face in obj.data.polygons:
        corners = []
        for index in face.loop_indices:
            vertex = obj.data.vertices[obj.data.loops[index].vertex_index]
            point = obj.matrix_world @ vertex.co
            actual_points.append(tuple(point))
            corners.append((*point, *uv_data[index].uv))
        material = obj.material_slots[face.material_index].material
        actual[(xml_name(material.name), signature(corners))] += 1
assert actual == expected, (
    "Geometry, UV, winding or material mismatch",
    sum((actual - expected).values()), sum((expected - actual).values()),
)
material_values = []
for symbol, name in materials.items():
    effect = dae.find(f"c:library_effects/c:effect[@id='{symbol}-effect']", ns)
    color = effect.find(".//c:lambert/c:diffuse/c:color", ns)
    opacity = float(effect.findtext(".//c:lambert/c:transparency/c:float", default="1", namespaces=ns))
    material = next(m for m in bpy.data.materials if xml_name(m.name) == name)
    from bpy_extras.node_shader_utils import PrincipledBSDFWrapper
    shader = PrincipledBSDFWrapper(material)
    if color is not None:
        expected_color = list(map(float, color.text.split()))[:3]
        def linear(v):
            return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
        expected_color = [linear(v) for v in expected_color]
        assert all(abs(a-b) < 1e-5 for a,b in zip(shader.base_color, expected_color)), (name, list(shader.base_color), expected_color)
        assert abs(shader.alpha-opacity) < 1e-5, (name, shader.alpha, opacity)
    else:
        # Texture tint and opacity are baked into companion PNGs.
        assert all(abs(v-1) < 1e-5 for v in shader.base_color)
        assert abs(shader.alpha-1) < 1e-5
    material_values.append({"name": name, "rgb": list(shader.base_color), "alpha": shader.alpha})
actual_bounds, expected_bounds = bounds(actual_points), bounds(expected_points)
assert all(
    abs(a - b) < 1e-4 for got, wanted in zip(actual_bounds, expected_bounds)
    for a, b in zip(got, wanted)
)
images = []
for material in bpy.data.materials:
    if not material.use_nodes:
        continue
    for node in material.node_tree.nodes:
        if node.type == "TEX_IMAGE" and node.image:
            image = node.image
            path = pathlib.Path(bpy.path.abspath(image.filepath))
            assert path.is_file() and all(size > 0 for size in image.size), image.name
            images.append({
                "file": path.name, "dimensions": list(image.size),
                "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
            })
expected_images = {
    hashlib.sha256((directory / image.findtext("c:init_from", namespaces=ns)).read_bytes()).hexdigest()
    for image in dae.findall("c:library_images/c:image", ns)
}
warnings = json.loads((directory / "fbx-warnings.json").read_text())
if not any("baked into PNG" in warning for warning in warnings):
    assert {image["sha256"] for image in images} == expected_images
stats = json.loads((directory / "fbx-stats.json").read_text())
assert len(bpy.context.scene.objects) == stats["nodes"], (len(bpy.context.scene.objects), stats)
assert len({obj.data.as_pointer() for obj in meshes}) == stats["meshes"], stats
assert all(obj.parent is not None for obj in meshes if obj.name != "Model")
assert all(obj.data.has_custom_normals for obj in meshes)
report = {
    "reader": "Blender " + bpy.app.version_string + " io_scene_fbx",
    "source": str(directory / "model.fbx"), "mesh_count": len(meshes),
    "triangle_count": sum(actual.values()), "expected_triangle_count": sum(expected.values()),
    "bounds": actual_bounds, "expected_bounds": expected_bounds, "images": images,
    "materials": material_values,
    "geometry_uv_winding_and_materials_match_to_four_decimals": True,
    "hierarchy_count_and_geometry_sharing_match": True, "custom_normals": True, "success": True,
}
(directory / "blender-fbx-check.json").write_text(json.dumps(report, indent=2) + "\n")
print("RYSMO_FBX_VERIFIED " + json.dumps(report))
