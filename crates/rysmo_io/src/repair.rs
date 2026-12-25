//! Repairs of small mesh defects in a saved model. Editing can leave a face that has lost
//! its area, is slightly bent or misses an edge. Refusing such a file would lose the work.
use rysmo_math::{DVec2, EPS, Plane};
use rysmo_mesh::{Edge, EdgeId, Face, FaceId, Loop, Vertex, VertexId, blocks::BlockMap};
use std::collections::{BTreeSet, HashSet};

/// Mends the faces and returns those left out because they have no area. New elements take
/// ids from `next`. References to missing vertices, short loops and overflowing coordinates
/// stay as they are for validation to refuse.
pub(crate) fn mend(
    vertices: &BlockMap<VertexId, Vertex>,
    edges: &mut BlockMap<EdgeId, Edge>,
    faces: &mut BlockMap<FaceId, Face>,
    next: &mut u64,
) -> BTreeSet<FaceId> {
    let mut id = || {
        let id = *next;
        *next = next.saturating_add(1);
        id
    };
    let mut removed = BTreeSet::new();
    let mut pairs: HashSet<_> = edges.values().map(|edge| pair(edge.v[0], edge.v[1])).collect();
    for face_id in faces.keys().copied().collect::<Vec<_>>() {
        let face = faces.get(&face_id).expect("listed face");
        if face.loops().any(|ring| ring.len() < 3)
            || face
                .loops()
                .flatten()
                .any(|v| vertices.get(v).is_none_or(|v| !v.pos.is_finite() || v.pos.abs().max_element() > 1e100))
        {
            continue;
        }
        let mut parts = Vec::new();
        match plane_of(vertices, &face.outer) {
            None => {
                removed.insert(face_id);
                faces.remove(&face_id);
                continue;
            }
            Some(plane) => {
                let distance = |v: &VertexId| plane.distance(vertices.get(v).expect("checked vertex").pos).abs();
                let farthest = face.loops().flatten().map(distance).fold(0., f64::max);
                if farthest.is_finite() && farthest > EPS * 10. {
                    parts = triangles(vertices, face, &plane);
                    if parts.is_empty() {
                        removed.insert(face_id);
                        faces.remove(&face_id);
                        continue;
                    }
                }
            }
        }
        let split = !parts.is_empty();
        let parts = if split { parts } else { vec![face.clone()] };
        for (i, part) in parts.into_iter().enumerate() {
            for (a, b) in part.loop_edges() {
                if a != b && pairs.insert(pair(a, b)) {
                    edges.insert(EdgeId(id()), Edge { soft: split, smooth: split, ..Edge::new(a, b) });
                }
            }
            if split {
                faces.insert(if i == 0 { face_id } else { FaceId(id()) }, part);
            }
        }
    }
    removed
}

fn pair(a: VertexId, b: VertexId) -> (VertexId, VertexId) {
    (a.min(b), a.max(b))
}

fn plane_of(vertices: &BlockMap<VertexId, Vertex>, ring: &[VertexId]) -> Option<Plane> {
    let points: Vec<_> = ring.iter().map(|v| vertices.get(v).expect("checked vertex").pos).collect();
    Plane::from_polygon(&points)
}

/// Whether a triangle has enough area for a plane through its own corners. The normal of a
/// very thin one is mostly rounding noise.
fn is_flat(vertices: &BlockMap<VertexId, Vertex>, corners: &[VertexId]) -> bool {
    plane_of(vertices, corners).is_some_and(|plane| {
        corners.iter().all(|v| plane.distance(vertices.get(v).expect("checked vertex").pos).abs() <= EPS * 5.)
    })
}

/// Triangles over the unmoved corners of a bent face; empty when none of them has an area.
fn triangles(vertices: &BlockMap<VertexId, Vertex>, face: &Face, plane: &Plane) -> Vec<Face> {
    let mut ids = Vec::new();
    let mut holes = Vec::new();
    for (index, ring) in face.loops().enumerate() {
        if index > 0 {
            holes.push(ids.len() as u32);
        }
        ids.extend(ring.iter().copied());
    }
    let points: Vec<DVec2> = ids.iter().map(|v| plane.to_2d(vertices.get(v).expect("checked vertex").pos)).collect();
    let mut indices = Vec::<u32>::new();
    earcut::Earcut::new().earcut(points.iter().map(|p| p.to_array()), &holes, &mut indices);
    let mut seen = BTreeSet::new();
    let triangles = indices.as_chunks::<3>().0.iter().filter_map(|triangle| {
        let [a, mut b, mut c] = triangle.map(|i| i as usize);
        if (points[b] - points[a]).perp_dot(points[c] - points[a]) < 0. {
            (b, c) = (c, b);
        }
        let outer = Loop::from_slice(&[ids[a], ids[b], ids[c]]);
        let mut key = outer.clone();
        key.sort();
        (is_flat(vertices, &outer) && seen.insert(key)).then(|| Face {
            outer,
            holes: Vec::new(),
            material: face.material,
            back_material: face.back_material,
            uv: face.uv,
            hidden: face.hidden,
        })
    });
    triangles.collect()
}
