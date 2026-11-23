"""Manual independent reader check for export_exchange output, without CI.

Run with Blender and an installed io_scene_3ds importer:
blender --background --factory-startup --python-exit-code 1 --python scripts/verify-3ds-blender.py -- output-directory
Compares the 3DS importer result with the separate COLLADA export, not a screenshot.
"""
import collections
import hashlib
import json
import pathlib
import sys
import xml.etree.ElementTree as ET

import addon_utils
import bpy

if addon_utils.enable("io_scene_3ds", default_set=False) is None:
    raise RuntimeError("Install Blender's io_scene_3ds importer before running this manual check.")
directory = pathlib.Path(sys.argv[sys.argv.index("--") + 1]).resolve()
bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.delete(use_global=False)
result = bpy.ops.import_scene.max3ds(
    filepath=str(directory / "model.3ds"), constrain_size=0,
    use_scene_unit=False, use_image_search=False, use_keyframes=False,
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
    corners = [tuple(round(float(value), 5) for value in corner) for corner in corners]
    return min(tuple(corners[i:] + corners[:i]) for i in range(3))


triangles = dae.findall(".//c:triangles", ns)
symbols = sorted(
    {node.attrib["material"] for node in triangles},
    key=lambda name: -1 if name == "m-default" else int(name.removeprefix("m-")),
)
materials = {symbol: f"m{index:05}" for index, symbol in enumerate(symbols)}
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
        actual[(material.name, signature(corners))] += 1
assert actual == expected, (
    "Geometry, UV, winding or material mismatch",
    sum((actual - expected).values()), sum((expected - actual).values()),
)
material_values = []
for symbol, name in materials.items():
    effect = dae.find(f"c:library_effects/c:effect[@id='{symbol}-effect']", ns)
    color = effect.find(".//c:lambert/c:diffuse/c:color", ns)
    opacity = float(effect.findtext(".//c:lambert/c:transparency/c:float", default="1", namespaces=ns))
    material = bpy.data.materials[name]
    if color is not None:
        expected_color = list(map(float, color.text.split()))[:3]
        # Unpainted 3DS faces use the viewport front colour; COLLADA uses white.
        if symbol == "m-default":
            expected_color = [0.96, 0.95, 0.92]
        assert all(abs(a - b) < 1e-5 for a, b in zip(material.diffuse_color[:3], expected_color)), (
            name, list(material.diffuse_color), expected_color,
        )
    assert abs(material.diffuse_color[3] - opacity) <= 0.0051
    material_values.append({"name": name, "rgba": list(material.diffuse_color)})
actual_bounds, expected_bounds = bounds(actual_points), bounds(expected_points)
assert all(
    abs(a - b) < 2e-5 for got, wanted in zip(actual_bounds, expected_bounds)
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
assert {image["sha256"] for image in images} == expected_images
report = {
    "reader": "Blender " + bpy.app.version_string + " io_scene_3ds",
    "source": str(directory / "model.3ds"), "mesh_count": len(meshes),
    "triangle_count": sum(actual.values()), "expected_triangle_count": sum(expected.values()),
    "bounds": actual_bounds, "expected_bounds": expected_bounds, "images": images,
    "materials": material_values,
    "geometry_uv_winding_and_materials_match_to_five_decimals": True, "success": True,
}
(directory / "blender-check.json").write_text(json.dumps(report, indent=2) + "\n")
print("RYSMO_3DS_VERIFIED " + json.dumps(report))
