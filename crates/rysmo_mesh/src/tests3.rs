//! Tests for edits near the tolerance, moved wires and invalid numbers.

use rysmo_math::{DVec3, EPS};

use crate::tests::{only_face, rect, v};
use crate::*;

fn polygon(m: &mut Mesh, points: &[DVec3]) {
    let lines: Vec<_> = (0..points.len()).map(|i| (points[i], points[(i + 1) % points.len()])).collect();
    m.add_lines(&lines, Some(DVec3::Z)).unwrap();
}

fn segments(m: &Mesh) -> Vec<(DVec3, DVec3)> {
    m.edges().map(|(id, _)| m.edge_points(id)).collect()
}

fn has_segment(m: &Mesh, a: DVec3, b: DVec3) -> bool {
    segments(m)
        .iter()
        .any(|(p, q)| (p.distance(a) < EPS && q.distance(b) < EPS) || (p.distance(b) < EPS && q.distance(a) < EPS))
}

#[test]
fn a_corner_moved_onto_another_leaves_no_spike_in_the_face() {
    let mut m = Mesh::new();
    polygon(
        &mut m,
        &[v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), v(3.0, 0.5, 0.0), v(2.0, 1.0, 0.0), v(2.0, 2.0, 0.0), v(0.0, 2.0, 0.0)],
    );
    let corner = m.find_vertex(v(2.0, 1.0, 0.0)).unwrap();
    m.move_vertices(&[corner].into(), v(0.0, -1.0, 0.0)).unwrap();
    m.validate().unwrap();
    let face = m.face(only_face(&m)).unwrap();
    assert_eq!(face.outer.len(), 4, "{:?}", m.loop_points(&face.outer));
    assert!(has_segment(&m, v(2.0, 0.0, 0.0), v(3.0, 0.5, 0.0)));
}

#[test]
fn a_wire_moved_along_another_shares_the_part_they_overlap() {
    let mut m = Mesh::new();
    m.add_line(v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), None).unwrap();
    let moved = m.add_line(v(1.0, 1.0, 0.0), v(3.0, 1.0, 0.0), None).unwrap();
    m.move_elements(&[Element::Edge(moved[0])], v(0.0, -1.0, 0.0)).unwrap();
    m.validate().unwrap();
    assert_eq!(m.edge_count(), 3, "{:?}", segments(&m));
    for x in 0..3 {
        assert!(has_segment(&m, v(x as f64, 0.0, 0.0), v(x as f64 + 1.0, 0.0, 0.0)));
    }
}

#[test]
fn a_wire_cannot_be_transformed_to_a_point() {
    let mut m = Mesh::new();
    let edge = m.add_line(v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), None).unwrap()[0];
    let before = m.clone();
    assert!(m.transform_elements(&[Element::Edge(edge)], |p| p * 1e-9).is_err());
    assert_eq!(m, before);
}

#[test]
fn a_circle_missing_the_part_taken_out_is_no_longer_a_circle() {
    let mut m = Mesh::new();
    let n = 8;
    let at = |i: usize| {
        let a = (i % n) as f64 / n as f64 * std::f64::consts::TAU;
        v(a.cos(), a.sin(), 0.0)
    };
    let edges = m.add_lines(&(0..n).map(|i| (at(i), at(i + 1))).collect::<Vec<_>>(), None).unwrap();
    m.erase(&[Element::Face(only_face(&m))]);
    let id = m
        .register_curve(
            &edges,
            Curve {
                kind: CurveKind::Circle,
                faceted: false,
                centre: DVec3::ZERO,
                normal: DVec3::Z,
                start: DVec3::X,
                radius: 1.0,
                segments: n as u32,
                sweep: 360.0,
            },
        )
        .unwrap();
    m.extract(&[Element::Edge(edges[0])]);
    assert_eq!(m.curve_edges(id).len(), n - 1);
    assert_eq!(m.curve(id).unwrap().kind, CurveKind::Polyline);
}

#[test]
fn invalid_numbers_are_refused_without_changing_the_mesh() {
    let mut m = Mesh::new();
    let edges = rect(&mut m, 0.0, 0.0, 1.0, 1.0, 0.0);
    let face = only_face(&m);
    let before = m.clone();
    for bad in [f64::NAN, f64::INFINITY] {
        assert!(m.push_pull(face, bad, false).is_err());
        assert!(m.offset_face(face, bad).is_err());
        assert!(m.offset_chain(&edges[..2], DVec3::Z, bad).is_err());
        assert!(m.add_line(DVec3::ZERO, v(bad, 0.0, 0.0), None).is_err());
    }
    assert_eq!(m, before);
}

fn moved(mesh: &Mesh, from: DVec3, offset: DVec3) -> Mesh {
    let mut mesh = mesh.clone();
    let corner = mesh.find_vertex(from).unwrap();
    mesh.move_vertices(&[corner].into(), offset).unwrap();
    mesh
}

#[test]
fn folding_a_face_with_corners_along_a_straight_side_leaves_no_empty_face() {
    let mut mesh = Mesh::new();
    rect(&mut mesh, 0., 0., 3., 1., 0.);
    // These lines keep a corner in the middle of the side.
    for x in [1., 2.] {
        mesh.add_line(DVec3::X * x, DVec3::new(x, 0., -1.), None).unwrap();
    }
    for corner in [DVec3::ZERO, DVec3::X, DVec3::X * 2., DVec3::X * 3., DVec3::new(3., 1., 0.), DVec3::Y] {
        for offset in [DVec3::Z * 0.5, DVec3::new(0.2, 0.1, 0.7)] {
            let folded = moved(&mesh, corner, offset);
            folded.validate().unwrap();
            // No gap: every edge of the old outline still has one face, every fold two.
            for (id, edge) in folded.edges() {
                let count = folded.faces_of_edge(id).len();
                let hanging = edge.v.iter().any(|v| folded.pos(*v).z == -1.);
                assert!(if hanging { count == 0 } else { count == 1 || count == 2 }, "{corner}: {count}");
            }
            let boundary = folded.edges().filter(|(id, _)| folded.faces_of_edge(*id).len() == 1).count();
            assert_eq!(boundary, 6, "{corner} by {offset}");
        }
    }
}

#[test]
fn splitting_a_bridge_edge_threads_both_passes_of_its_face() {
    let mut mesh = Mesh::new();
    rect(&mut mesh, 0., 0., 4., 4., 0.);
    rect(&mut mesh, 1., 1., 3., 3., 0.);
    mesh.add_line(DVec3::new(0., 0., 0.), DVec3::new(1., 1., 0.), None).unwrap();
    let bridge = mesh.edges_along(DVec3::ZERO, DVec3::new(1., 1., 0.))[0];
    let [a, b] = mesh.edge(bridge).unwrap().v;
    let passes = |f: &crate::Face| f.loop_edges().iter().filter(|s| **s == (a, b) || **s == (b, a)).count();
    assert!(mesh.faces().any(|(_, f)| passes(f) == 2));
    mesh.add_line(DVec3::new(0.5, 0.5, -1.), DVec3::new(0.5, 0.5, 1.), None).unwrap();
    mesh.validate().unwrap();
}

#[test]
fn erasing_an_edge_between_nearly_coplanar_faces_keeps_every_boundary_edge() {
    let mut mesh = Mesh::new();
    rect(&mut mesh, 0., 0., 1., 1., 0.);
    rect(&mut mesh, 1., 0., 9., 1., 0.);
    let far = [DVec3::new(9., 0., 0.), DVec3::new(9., 1., 0.)].map(|p| mesh.find_vertex(p).unwrap());
    for drop in [2e-6, 4e-6, 8e-6, 1.6e-5] {
        let mut mesh = mesh.clone();
        mesh.move_vertices(&far.into(), DVec3::NEG_Z * drop).unwrap();
        let shared = mesh.edges_along(DVec3::X, DVec3::new(1., 1., 0.))[0];
        mesh.erase(&[Element::Edge(shared)]);
        mesh.validate().unwrap();
    }
}

#[test]
fn copying_a_box_with_a_hole_through_it_keeps_the_hole() {
    let mut mesh = Mesh::new();
    rect(&mut mesh, 0., 0., 4., 4., 0.);
    mesh.push_pull(only_face(&mesh), -1., false).unwrap();
    rect(&mut mesh, 1., 1., 2., 2., 1.);
    let inner = mesh.pick_face(&rysmo_math::Ray::new(DVec3::new(1.5, 1.5, 5.), DVec3::NEG_Z)).unwrap().0;
    mesh.push_pull(inner, -1., false).unwrap();
    assert_eq!(mesh.faces().filter(|(_, f)| f.holes.len() == 1).count(), 2);
    // One wall of the hole is less flat than the rest of the box.
    let corner = mesh.find_vertex(DVec3::new(1., 1., 1.)).unwrap();
    mesh.deform_vertices(&[corner].into(), |p| p + DVec3::X * 6e-6).unwrap();
    let all: Vec<_> = mesh.faces().map(|(id, _)| Element::Face(id)).collect();
    mesh.copy_elements(&all, DVec3::X * 10., 1).unwrap();
    mesh.validate().unwrap();
    assert_eq!(mesh.face_count(), all.len() * 2);
    assert_eq!(mesh.faces().filter(|(_, f)| f.holes.len() == 1).count(), 4);
}

#[test]
fn folding_away_from_a_slanted_side_leaves_no_empty_face() {
    let mut mesh = Mesh::new();
    // The third corner lies on the line between its neighbours, held there by a loose edge.
    let corners = [v(0.5, 2., 0.), v(0., 0., 0.), v(6., 5., 0.) * 0.4, v(6., 5., 0.), v(2., 6., 0.)];
    polygon(&mut mesh, &corners);
    mesh.add_line(corners[2], corners[2] - DVec3::Z, None).unwrap();
    for moving in [&corners[..1], &corners[4..], &corners[1..4]] {
        let mut mesh = mesh.clone();
        let vertices = moving.iter().map(|p| mesh.find_vertex(*p).unwrap()).collect();
        mesh.move_vertices(&vertices, DVec3::Z * 0.5).unwrap();
        mesh.validate().unwrap();
        // The faces along the side still end at its middle corner.
        let lift = if moving.len() == 3 { DVec3::Z * 0.5 } else { DVec3::ZERO };
        for (a, b) in [(1, 2), (2, 3)] {
            let edge = mesh.edges_along(corners[a] + lift, corners[b] + lift)[0];
            assert_eq!(mesh.faces_of_edge(edge).len(), 1);
        }
    }
}

#[test]
fn a_face_that_drifted_off_its_plane_is_folded_with_soft_edges() {
    let mut mesh = Mesh::new();
    rect(&mut mesh, 0., 0., 4., 4., 0.);
    let face = only_face(&mesh);
    let before = mesh.clone();
    let corner = mesh.find_vertex(DVec3::ZERO).unwrap();
    mesh.vertices.get_mut(&corner).unwrap().pos.z = 1e-4;
    assert!(mesh.validate().is_err());
    mesh.fold_bent_faces(&before);
    mesh.validate().unwrap();
    assert_eq!(mesh.face_count(), 2);
    assert!(mesh.face(face).is_some());
    let folds: Vec<_> = mesh.edges().filter(|(id, _)| mesh.faces_of_edge(*id).len() == 2).collect();
    assert!(folds.len() == 1 && folds[0].1.soft && folds[0].1.smooth);
}

#[test]
fn copies_over_other_geometry_look_only_at_what_is_near_each_plane() {
    let mut mesh = Mesh::new();
    for k in 0..90 {
        // Boxes turned every way, so hardly any two faces share a plane.
        let turn = rysmo_math::DQuat::from_rotation_x(k as f64) * rysmo_math::DQuat::from_rotation_y(k as f64 * 1.7);
        let at = DVec3::new((k % 5) as f64, (k / 5 % 5) as f64, (k / 25) as f64) * 0.9;
        let mut piece = Mesh::new();
        rect(&mut piece, 0., 0., 1., 1., 0.);
        piece.push_pull(only_face(&piece), -1., false).unwrap();
        mesh.stamp(&Template::whole(&piece), |p| turn * p + at).unwrap();
    }
    let all: Vec<_> = mesh.faces().map(|(id, _)| Element::Face(id)).collect();
    crate::region::EXAMINED.set(0);
    mesh.copy_elements(&all, DVec3::new(0.31, 0.17, 0.23), 1).unwrap();
    mesh.validate().unwrap();
    // Every plane used to look at everything in the box around it, 900 thousand times in all.
    assert!(crate::region::EXAMINED.get() < 200_000, "{}", crate::region::EXAMINED.get());
}
