#!/usr/bin/env python3
"""Generate the deterministic 72,000-face Rysmo large-model benchmark fixture."""

import argparse
import json
from pathlib import Path


def build_model() -> dict:
    definitions = []
    vertices = []
    edges = []
    faces = []
    instances = []

    # Each independently defined 0.2 m cube is scaled by five in its instance.
    # This intentionally stresses definition/instance traversal and renderer
    # scene conversion while keeping the on-disk fixture compact and repeatable.
    vertex_positions = [
        [0.0, 0.0, 0.0],
        [0.2, 0.0, 0.0],
        [0.2, 0.2, 0.0],
        [0.0, 0.2, 0.0],
        [0.0, 0.0, 0.2],
        [0.2, 0.0, 0.2],
        [0.2, 0.2, 0.2],
        [0.0, 0.2, 0.2],
    ]
    edge_vertices = [
        [0, 1], [1, 2], [2, 3], [3, 0],
        [4, 5], [5, 6], [6, 7], [7, 4],
        [0, 4], [1, 5], [2, 6], [3, 7],
    ]
    face_vertices = [
        [0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4],
        [1, 2, 6, 5], [2, 3, 7, 6], [3, 0, 4, 7],
    ]

    for index in range(12_000):
        column = index // 1_200
        local_index = index % 1_200
        base = 1_020 + column * 1_000_000 + local_index * 100
        definition_id = base
        first_vertex_id = base + 1
        first_edge_id = base + 10
        first_face_id = base + 30

        definitions.append({"id": definition_id, "name": "Block"})
        vertices.extend(
            {"id": first_vertex_id + offset, "in": definition_id, "p": point}
            for offset, point in enumerate(vertex_positions)
        )
        edges.extend(
            {
                "id": first_edge_id + offset,
                "in": definition_id,
                "v": [first_vertex_id + vertex for vertex in pair],
                **({"soft": True, "smooth": True} if offset == 10 else {}),
            }
            for offset, pair in enumerate(edge_vertices)
        )
        faces.extend(
            {
                "id": first_face_id + offset,
                "in": definition_id,
                "outer": [first_vertex_id + vertex for vertex in loop],
            }
            for offset, loop in enumerate(face_vertices)
        )

        # Arrange repeated 20 × 20 × 3 blocks in ten widely spaced columns.
        layer = index // 400
        instances.append(
            {
                "id": base + 70,
                "def": definition_id,
                "o": [
                    float((column * 1_000 + (index % 20) * 13) / 10),
                    float(((index // 20) % 20) * 13 / 10),
                    float((layer % 3) * 13 / 10),
                ],
                "x": [5, 0, 0],
                "y": [0, 5, 0],
                "z": [0, 0, 5],
                "material": 10,
            }
        )

    return {
        "format": "rysmo",
        "version": 17,
        "length_unit": "m",
        "display_units": "m",
        "definitions": definitions,
        "materials": [{"id": 10, "name": "Oak", "color": [0.8, 0.6, 0.4, 1.0]}],
        "vertices": vertices,
        "edges": edges,
        "faces": faces,
        "instances": instances,
        "camera": {
            "target": [12.8, 12.8, 1.5],
            "distance": 55,
            "yaw": -0.9,
            "pitch": 0.7,
            "fov_y": 0.7,
            "parallel": False,
            "eye_base_z": 0,
        },
        "style": {"lighting": "flat", "tone_mapping": "none"},
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path("target/perf-large.rysmo"),
        help="fixture path (default: target/perf-large.rysmo)",
    )
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(build_model(), separators=(",", ":")))
    print(f"Wrote {args.output}: 72,000 faces, 12,000 instances")


if __name__ == "__main__":
    main()
