//! Triangulating faces for drawing and export.

use rysmo_math::{DVec2, DVec3, Plane};

use crate::ids::{FaceId, VertexId};
use crate::mesh::Mesh;

/// Triangles covering a face, wound counter-clockwise seen from its front.
pub fn triangulate_face(mesh: &Mesh, f: FaceId) -> Vec<[VertexId; 3]> {
    if let Some(face) = mesh.face(f).filter(|face| face.holes.is_empty())
        && let Some(triangles) =
            mesh.with_loop_points(&face.outer, |points| simple(points, &Plane::from_polygon(points)?))
    {
        return triangles.iter().map(|t| t.map(|at| face.outer[at as usize])).collect();
    }
    let mut facets = Facets::default();
    facets.fill(mesh, f);
    facets.triangles.iter().map(|t| t.map(|at| facets.corners[at as usize])).collect()
}

/// A face cut into triangles. Filling it again reuses its memory.
#[derive(Default)]
pub struct Facets {
    /// The corners of the outline, then those of the holes, and where they are.
    pub corners: Vec<VertexId>,
    pub points: Vec<DVec3>,
    /// Indices of corners, counter-clockwise seen from the face's front.
    pub triangles: Vec<[u32; 3]>,
    flat: Vec<DVec2>,
    holes: Vec<u32>,
    indices: Vec<u32>,
    cutter: Option<earcut::Earcut<f64>>,
}

impl Facets {
    /// Takes a face and returns its normal, if it has one.
    pub fn fill(&mut self, mesh: &Mesh, f: FaceId) -> Option<DVec3> {
        self.corners.clear();
        self.points.clear();
        self.triangles.clear();
        self.holes.clear();
        let face = mesh.face(f)?;
        self.corners.extend(&face.outer);
        for hole in &face.holes {
            self.holes.push(self.corners.len() as u32);
            self.corners.extend(hole);
        }
        self.points.extend(self.corners.iter().map(|v| mesh.pos(*v)));
        let plane = Plane::from_polygon(&self.points[..face.outer.len()])?;
        if self.holes.is_empty()
            && let Some(triangles) = simple(&self.points, &plane)
        {
            self.triangles.extend(triangles);
            return Some(plane.normal);
        }
        let (x, y) = plane.basis();
        self.flat.clear();
        self.flat.extend(self.points.iter().map(|p| DVec2::new(x.dot(*p), y.dot(*p))));
        let cutter = self.cutter.get_or_insert_with(earcut::Earcut::new);
        cut(cutter, &self.flat, &self.holes, &mut self.indices, &mut self.triangles);
        Some(plane.normal)
    }
}

/// The triangles of an outline with three or four corners that turns the same way at
/// each of them.
fn simple(points: &[DVec3], plane: &Plane) -> Option<&'static [[u32; 3]]> {
    if !matches!(points.len(), 3 | 4) {
        return None;
    }
    let (x, y) = plane.basis();
    let flat = |p: DVec3| DVec2::new(x.dot(p), y.dot(p));
    match *points {
        [a, b, c] => convex([a, b, c].map(flat)).then_some(&[[0, 1, 2]]),
        [a, b, c, d] => convex([a, b, c, d].map(flat)).then_some(&[[0, 1, 2], [0, 2, 3]]),
        _ => None,
    }
}

/// Whether the outline turns left at every corner.
fn convex<const N: usize>(p: [DVec2; N]) -> bool {
    (0..N).all(|i| (p[(i + 1) % N] - p[i]).perp_dot(p[(i + 2) % N] - p[(i + 1) % N]) > 1e-12)
}

/// Appends counter-clockwise triangles of an outline followed by its holes.
fn cut(
    cutter: &mut earcut::Earcut<f64>,
    pts: &[DVec2],
    holes: &[u32],
    indices: &mut Vec<u32>,
    triangles: &mut Vec<[u32; 3]>,
) {
    cutter.earcut(pts.iter().map(|p| [p.x, p.y]), holes, indices);
    triangles.extend(indices.as_chunks::<3>().0.iter().map(|&[a, b, c]| {
        let [p, q, r] = [a, b, c].map(|at| pts[at as usize]);
        if (q - p).perp_dot(r - p) > 0.0 { [a, b, c] } else { [a, c, b] }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_outlines_are_cut_like_large_ones() {
        let cut = |points: &[DVec2]| {
            let mut triangles = Vec::new();
            super::cut(&mut earcut::Earcut::new(), points, &[], &mut Vec::new(), &mut triangles);
            triangles
        };
        let sorted = |mut triangles: Vec<[u32; 3]>| {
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
            assert_eq!(sorted(cut(&quad)), sorted(vec![[0, 1, 2], [0, 2, 3]]), "{step}");
            let triangle = [0.1, 2.3, 4.4].map(corner);
            assert!(convex(triangle));
            assert_eq!(sorted(cut(&triangle)), [[0, 1, 2]]);
        }
    }
    #[test]
    fn filling_again_leaves_nothing_of_the_face_before() {
        let mut mesh = Mesh::new();
        let ring = |points: &[(f64, f64)], z: f64| -> Vec<(DVec3, DVec3)> {
            let at = |i: usize| DVec3::new(points[i % points.len()].0, points[i % points.len()].1, z);
            (0..points.len()).map(|i| (at(i), at(i + 1))).collect()
        };
        mesh.add_lines(&ring(&[(0., 0.), (6., 0.), (6., 6.), (0., 6.)], 0.), Some(DVec3::Z)).unwrap();
        mesh.add_lines(&ring(&[(1., 1.), (3., 1.), (3., 3.), (1., 3.)], 0.), Some(DVec3::Z)).unwrap();
        mesh.add_lines(&ring(&[(0., 0.), (4., 0.), (4., 1.), (1., 1.), (1., 4.), (0., 4.)], 2.), None).unwrap();
        mesh.add_lines(&ring(&[(0., 0.), (1., 0.), (0., 1.)], 4.), None).unwrap();
        assert!(mesh.faces().any(|(_, face)| !face.holes.is_empty()));
        let mut facets = Facets::default();
        for _ in 0..2 {
            for (id, _) in mesh.faces() {
                assert_eq!(facets.fill(&mesh, id), mesh.face_normal(id));
                let ids: Vec<_> = facets.triangles.iter().map(|t| t.map(|at| facets.corners[at as usize])).collect();
                assert_eq!(ids, triangulate_face(&mesh, id));
                let area = |t: &[u32; 3]| {
                    let [a, b, c] = t.map(|at| facets.points[at as usize]);
                    (b - a).cross(c - a).length() / 2.
                };
                assert!((facets.triangles.iter().map(area).sum::<f64>() - mesh.face_area(id)).abs() < 1e-9);
            }
        }
        assert_eq!(facets.fill(&mesh, FaceId(u64::MAX)), None);
        assert!(facets.triangles.is_empty());
    }
}
