//! Triangulating faces for drawing and export.

use rysmo_math::{DVec2, DVec3};

use crate::ids::{FaceId, VertexId};
use crate::mesh::Mesh;

/// Triangles covering a face, wound counter-clockwise seen from its front.
pub fn triangulate_face(mesh: &Mesh, f: FaceId) -> Vec<[VertexId; 3]> {
    let mut triangles = Vec::new();
    triangulate_into(mesh, f, &mut triangles);
    triangles
}

/// Replaces `triangles` with those of a face and returns the face's normal, if it has one.
pub fn triangulate_into(mesh: &Mesh, f: FaceId, triangles: &mut Vec<[VertexId; 3]>) -> Option<DVec3> {
    triangles.clear();
    let (face, plane) = (mesh.face(f)?, mesh.face_plane(f)?);
    let (x, y) = plane.basis();
    let point = |v: VertexId| {
        let p = mesh.pos(v);
        DVec2::new(x.dot(p), y.dot(p))
    };
    if face.holes.is_empty() {
        match face.outer[..] {
            [a, b, c] if convex([a, b, c].map(point)) => {
                triangles.push([a, b, c]);
                return Some(plane.normal);
            }
            [a, b, c, d] if convex([a, b, c, d].map(point)) => {
                triangles.extend([[a, b, c], [a, c, d]]);
                return Some(plane.normal);
            }
            _ => {}
        }
    }
    let count = face.loops().map(Vec::len).sum();
    let mut ids: Vec<VertexId> = Vec::with_capacity(count);
    let mut pts: Vec<DVec2> = Vec::with_capacity(count);
    let mut holes: Vec<u32> = Vec::with_capacity(face.holes.len());
    for (i, l) in face.loops().enumerate() {
        if i > 0 {
            holes.push(ids.len() as u32);
        }
        for v in l {
            ids.push(*v);
            pts.push(point(*v));
        }
    }
    triangles.extend(cut(&pts, &holes).into_iter().map(|t| t.map(|at| ids[at])));
    Some(plane.normal)
}

/// Whether the outline turns left at every corner.
fn convex<const N: usize>(p: [DVec2; N]) -> bool {
    (0..N).all(|i| (p[(i + 1) % N] - p[i]).perp_dot(p[(i + 2) % N] - p[(i + 1) % N]) > 1e-12)
}

/// Counter-clockwise triangles of an outline followed by its holes.
fn cut(pts: &[DVec2], holes: &[u32]) -> Vec<[usize; 3]> {
    let mut tris: Vec<u32> = Vec::with_capacity(pts.len() * 3);
    earcut::Earcut::new().earcut(pts.iter().map(|p| [p.x, p.y]), holes, &mut tris);
    tris.as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|at| at as usize);
            let ccw = (pts[b] - pts[a]).perp_dot(pts[c] - pts[a]) > 0.0;
            if ccw { [a, b, c] } else { [a, c, b] }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_outlines_are_cut_like_large_ones() {
        let sorted = |mut triangles: Vec<[usize; 3]>| {
            for triangle in &mut triangles {
                let first = (0..3).min_by_key(|at| triangle[*at]).unwrap();
                triangle.rotate_left(first);
            }
            triangles.sort_unstable();
            triangles
        };
        for step in 0..400 {
            let turn = step as f64 * 0.37;
            let corner = |at: f64| DVec2::from_angle(turn + at) * DVec2::new(1. + (step % 7) as f64, 1.);
            let quad = [0.1, 1.3, 2.9, 4.4].map(corner);
            assert!(convex(quad));
            assert_eq!(sorted(cut(&quad, &[])), sorted(vec![[0, 1, 2], [0, 2, 3]]), "{step}");
            let triangle = [0.1, 2.3, 4.4].map(corner);
            assert!(convex(triangle));
            assert_eq!(sorted(cut(&triangle, &[])), [[0, 1, 2]]);
        }
    }
}
