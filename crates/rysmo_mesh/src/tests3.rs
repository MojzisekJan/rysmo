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
