use rysmo_math::{Axis, DVec2, DVec3, OrbitCamera, Plane, View};
use rysmo_mesh::Mesh;

use crate::*;

fn unit_box() -> Mesh {
    let mut m = Mesh::new();
    let p = [DVec3::ZERO, DVec3::X, DVec3::new(1.0, 1.0, 0.0), DVec3::Y];
    let lines: Vec<_> = (0..4).map(|i| (p[i], p[(i + 1) % 4])).collect();
    m.add_lines(&lines, None).unwrap();
    let f = m.faces().next().unwrap().0;
    m.push_pull(f, -1.0, false).unwrap();
    m
}

#[test]
fn mesh_index_defers_search_trees_but_keeps_exact_bounds() {
    let expected_mesh = unit_box();
    let expected = expected_mesh.view().bounds().expanded(rysmo_math::EPS * 4.);
    let mesh = unit_box();
    let index = MeshIndex::new(&mesh);
    assert!(index.view.get().is_none(), "constructing placement bounds must not build mesh query trees");
    assert_eq!(index.bounds(), expected);

    let view = index.view(&mesh);
    assert_eq!(view.bounds(), expected_mesh.view().bounds());
    assert!(index.view.get().is_some(), "first mesh query should initialize its search trees");
}

#[test]
fn refitted_placements_match_rebuilt_picking_and_inference() {
    let active_mesh = Mesh::new();
    let mesh = Arc::new(unit_box());
    let active = Arc::new(MeshIndex::new(&active_mesh));
    let index = Arc::new(MeshIndex::new(&mesh));
    let empty = Arc::new(MeshIndex::new(&active_mesh));
    let mut others: Vec<_> = (0..32)
        .map(|i| Other {
            clips: Vec::new(),
            mesh: mesh.clone(),
            to_local: DMat4::from_translation(DVec3::new((i % 8) as f64 * 2., (i / 8) as f64 * 2., 0.)),
            instance: Some(InstanceId(i + 1)),
        })
        .collect();
    let mut indices = vec![index; others.len()];
    let placements = |indices: &[Arc<MeshIndex>], others: &[Other]| {
        indices.iter().zip(others).map(|(index, other)| (index.clone(), other.to_local)).collect()
    };
    let mut old = Accel::new(active.clone(), placements(&indices, &others));
    let unchanged = Accel::updated(active.clone(), placements(&indices, &others), Some(&old));
    assert!(Arc::ptr_eq(&old.placed, &unchanged.placed));
    let view = OrbitCamera { target: DVec3::new(7., 3., 0.), distance: 24., ..Default::default() }
        .view(DVec2::new(600., 400.));
    let mut saw_refit = false;
    let mut saw_rebuild = false;
    for step in 0..12 {
        others[step % 8].to_local = DMat4::from_scale_rotation_translation(
            DVec3::new(-1., 1.5, 0.75),
            rysmo_math::DQuat::from_rotation_z(step as f64 * 0.1),
            DVec3::new(step as f64, 3., 1.),
        );
        if step == 8 {
            others[10].mesh = Arc::new(Mesh::new());
            indices[10] = empty.clone();
        }
        if step == 9 {
            others[10].mesh = mesh.clone();
            indices[10] = Arc::new(MeshIndex::new(&mesh));
        }
        if step == 10 {
            others.pop();
            indices.pop();
        }
        let updated = Accel::updated(active.clone(), placements(&indices, &others), Some(&old));
        let rebuilt = Accel::new(active.clone(), placements(&indices, &others));
        saw_refit |= updated.refitted > 0;
        saw_rebuild |= step > 0 && updated.refitted == 0;
        for x in (0..600).step_by(23) {
            for y in (0..400).step_by(23) {
                let query = |accel| Query {
                    show_hidden: false,
                    axes: Default::default(),
                    mesh: &active_mesh,
                    view: &view,
                    cursor: DVec2::new(x as f64, y as f64),
                    from: None,
                    lock: None,
                    hints: &[],
                    scale: 1.,
                    others: &others,
                    accel: Some(accel),
                    guides: &[],
                    clips: Vec::new(),
                };
                assert_eq!(pick(&query(&updated)), pick(&query(&rebuilt)), "step {step}, cursor {x}, {y}");
                assert_eq!(infer(&query(&updated)), infer(&query(&rebuilt)), "step {step}, cursor {x}, {y}");
            }
        }
        old = updated;
    }
    assert!(saw_refit && saw_rebuild);
}

fn view() -> View {
    // Looking from the front right, above: the corner (1, 0, 1) faces the camera and
    // (0, 1, 0) is hidden behind the box.
    let cam = OrbitCamera {
        target: DVec3::new(0.5, 0.5, 0.5),
        distance: 6.0,
        yaw: -0.8,
        pitch: 0.5,
        fov_y: 0.7,
        parallel: false,
        eye_base_z: 0.0,
        roll: 0.,
    };
    cam.view(DVec2::new(800.0, 600.0))
}

fn query<'a>(m: &'a Mesh, v: &'a View, at: DVec3, from: Option<DVec3>, hints: &'a [DVec3]) -> Inference {
    let cursor = v.project(at).unwrap();
    infer(&Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: m,
        view: v,
        cursor,
        from,
        lock: None,
        hints,
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    })
}

#[test]
fn snaps_to_a_visible_endpoint() {
    let m = unit_box();
    let v = view();
    let i = query(&m, &v, DVec3::new(1.0, 0.0, 1.0), None, &[]);
    assert_eq!(i.kind, Kind::Endpoint);
    assert!(i.point.distance(DVec3::new(1.0, 0.0, 1.0)) < 1e-9);
    assert!(i.edge.is_some());
    assert_eq!(i.kind.tooltip(), "Endpoint");
}

#[test]
fn endpoint_snaps_from_a_few_pixels_away() {
    let m = unit_box();
    let v = view();
    let c = v.project(DVec3::new(1.0, 0.0, 1.0)).unwrap() + DVec2::new(4.0, -3.0);
    let i = infer(&Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: &m,
        view: &v,
        cursor: c,
        from: None,
        lock: None,
        hints: &[],
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    });
    assert_eq!(i.kind, Kind::Endpoint);
}

#[test]
fn hidden_endpoint_is_ignored() {
    let m = unit_box();
    let v = view();
    let i = query(&m, &v, DVec3::new(0.0, 1.0, 0.0), None, &[]);
    assert_ne!(i.kind, Kind::Endpoint);
}

#[test]
fn snaps_to_a_midpoint() {
    let m = unit_box();
    let v = view();
    let i = query(&m, &v, DVec3::new(0.5, 0.0, 1.0), None, &[]);
    assert_eq!(i.kind, Kind::Midpoint);
    assert!(i.point.distance(DVec3::new(0.5, 0.0, 1.0)) < 1e-9);
}

#[test]
fn snaps_onto_an_edge() {
    let m = unit_box();
    let v = view();
    let i = query(&m, &v, DVec3::new(0.2, 0.0, 1.0), None, &[]);
    assert_eq!(i.kind, Kind::OnEdge);
    assert!(i.point.distance(DVec3::new(0.2, 0.0, 1.0)) < 1e-6);
    assert!(i.edge.is_some());
}

#[test]
fn finds_a_face_and_its_plane() {
    let m = unit_box();
    let v = view();
    let i = query(&m, &v, DVec3::new(0.3, 0.4, 1.0), None, &[]);
    assert_eq!(i.kind, Kind::OnFace);
    assert!(i.point.distance(DVec3::new(0.3, 0.4, 1.0)) < 1e-6);
    let plane = i.plane.unwrap();
    assert!(plane.normal.z > 0.99);
    assert!(i.face.is_some());
}

#[test]
fn falls_back_to_the_ground() {
    let m = unit_box();
    let v = view();
    let i = query(&m, &v, DVec3::new(3.0, -2.0, 0.0), None, &[]);
    assert_eq!(i.kind, Kind::Ground);
    assert!(i.point.distance(DVec3::new(3.0, -2.0, 0.0)) < 1e-6);
}

#[test]
fn snaps_to_the_origin() {
    let m = Mesh::new();
    let v = view();
    let i = query(&m, &v, DVec3::ZERO, None, &[]);
    assert_eq!(i.kind, Kind::Origin);
}

#[test]
fn infers_axes_from_the_start_point() {
    let m = Mesh::new();
    let v = view();
    let from = DVec3::new(2.0, -1.0, 0.0);
    for (a, target) in
        [(Axis::X, from + DVec3::X * 1.5), (Axis::Y, from + DVec3::Y * 1.5), (Axis::Z, from + DVec3::Z * 1.5)]
    {
        let i = query(&m, &v, target, Some(from), &[]);
        assert_eq!(i.kind, Kind::OnAxis(a), "expected the {a:?} axis");
        assert!(i.point.distance(target) < 1e-6);
        assert!(i.guide.is_some());
    }
    assert_eq!(Kind::OnAxis(Axis::Y).tooltip(), "On Green Axis");
}

#[test]
fn axis_inference_tolerates_a_slightly_off_cursor() {
    let m = Mesh::new();
    let v = view();
    let from = DVec3::new(2.0, -1.0, 0.0);
    let c = v.project(from + DVec3::X * 1.5).unwrap() + DVec2::new(0.0, 4.0);
    let i = infer(&Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: &m,
        view: &v,
        cursor: c,
        from: Some(from),
        lock: None,
        hints: &[],
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    });
    assert_eq!(i.kind, Kind::OnAxis(Axis::X));
    assert!((i.point.y - from.y).abs() < 1e-9 && (i.point.z - from.z).abs() < 1e-9);
}

#[test]
fn two_axis_lines_cross() {
    let m = Mesh::new();
    let v = view();
    let from = DVec3::new(3.0, -1.0, 0.0);
    let hint = [DVec3::new(1.5, 1.0, 0.0)];
    let i = query(&m, &v, DVec3::new(3.0, 1.0, 0.0), Some(from), &hint);
    assert_eq!(i.kind, Kind::Intersection);
    assert!(i.point.distance(DVec3::new(3.0, 1.0, 0.0)) < 1e-9);
}

#[test]
fn from_point_inference_without_a_start() {
    let m = Mesh::new();
    let v = view();
    let hint = [DVec3::new(1.5, 1.0, 0.0)];
    let i = query(&m, &v, DVec3::new(3.5, 1.0, 0.0), None, &hint);
    assert_eq!(i.kind, Kind::FromPoint(Axis::X));
}

#[test]
fn locked_line_slides_and_borrows_points() {
    let m = unit_box();
    let v = view();
    let origin = DVec3::new(3.0, 0.0, 0.0);
    let lock = Some(Lock::Line { origin, dir: DVec3::Z, axis: Some(Axis::Z) });
    // Far from the line, the point still lies on it.
    let c = v.project(DVec3::new(2.0, -2.0, 0.5)).unwrap();
    let i = infer(&Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: &m,
        view: &v,
        cursor: c,
        from: Some(origin),
        lock,
        hints: &[],
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    });
    assert!((i.point.x - 3.0).abs() < 1e-9 && i.point.y.abs() < 1e-9);
    // Hovering the box's top corner matches its height.
    let c = v.project(DVec3::new(1.0, 0.0, 1.0)).unwrap();
    let i = infer(&Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: &m,
        view: &v,
        cursor: c,
        from: Some(origin),
        lock,
        hints: &[],
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    });
    assert!(i.point.distance(DVec3::new(3.0, 0.0, 1.0)) < 1e-9);
}

#[test]
fn locked_plane_projects() {
    let m = Mesh::new();
    let v = view();
    let plane = Plane::new(DVec3::Z, DVec3::new(0.0, 0.0, 2.0));
    let c = v.project(DVec3::new(1.0, 1.0, 2.0)).unwrap();
    let i = infer(&Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: &m,
        view: &v,
        cursor: c,
        from: None,
        lock: Some(Lock::Plane(plane)),
        hints: &[],
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    });
    assert!(i.point.distance(DVec3::new(1.0, 1.0, 2.0)) < 1e-6);
}

#[test]
fn shift_lock_follows_the_inference() {
    let m = unit_box();
    let v = view();
    let from = DVec3::new(2.0, -1.0, 0.0);
    let i = query(&m, &v, from + DVec3::X, Some(from), &[]);
    assert_eq!(i.lock_for(Some(from), &m), Some(Lock::Line { origin: from, dir: DVec3::X, axis: Some(Axis::X) }));
    let f = query(&m, &v, DVec3::new(0.3, 0.4, 1.0), None, &[]);
    assert!(matches!(f.lock_for(None, &m), Some(Lock::Plane(_))));
}

#[test]
fn pick_edge_finds_the_nearest_visible_edge() {
    let m = unit_box();
    let v = view();
    let c = v.project(DVec3::new(0.3, 0.0, 1.0)).unwrap();
    let e = pick_edge(&m, &v, c, 1.0).unwrap();
    let (a, b) = m.edge_points(e);
    assert!((a.z - 1.0).abs() < 1e-9 && (b.z - 1.0).abs() < 1e-9 && a.y.abs() < 1e-9 && b.y.abs() < 1e-9);
}

#[test]
fn hidden_edge_is_ignored() {
    let m = unit_box();
    let v = view();
    // The back vertical edge at (0, 1) is behind the box from this camera.
    let i = query(&m, &v, DVec3::new(0.0, 1.0, 0.5), None, &[]);
    assert_eq!(i.kind, Kind::OnFace, "got {:?} at {:?}", i.kind, i.point);
}

#[test]
fn snaps_to_a_placed_component_and_picks_it() {
    let comp = unit_box();
    let empty = Mesh::new();
    let v = view();
    let t = rysmo_math::DMat4::from_translation(DVec3::new(2.0, 0.0, 0.0));
    let iid = rysmo_mesh::InstanceId(99);
    let others =
        [Other { clips: Vec::new(), mesh: std::sync::Arc::new(comp.clone()), to_local: t, instance: Some(iid) }];
    let q = |at: DVec3| {
        let cursor = v.project(at).unwrap();
        Query {
            show_hidden: false,
            clips: Vec::new(),
            axes: Default::default(),
            mesh: &empty,
            view: &v,
            cursor,
            from: None,
            lock: None,
            hints: &[],
            scale: 1.0,
            others: &others,
            accel: None,
            guides: &[],
        }
    };
    let i = infer(&q(DVec3::new(3.0, 0.0, 1.0)));
    assert_eq!(i.kind, Kind::Endpoint);
    assert_eq!(i.instance, Some(iid));
    assert!(i.edge.is_none());
    let f = infer(&q(DVec3::new(2.5, 0.5, 1.0)));
    assert_eq!(f.kind, Kind::OnFace);
    assert!((f.point - DVec3::new(2.5, 0.5, 1.0)).length() < 1e-6);
    assert!(f.plane.unwrap().normal.z > 0.99);
    assert_eq!(pick(&q(DVec3::new(2.5, 0.5, 1.0))), Pick::Element(rysmo_mesh::Element::Instance(iid)));
    assert_eq!(pick(&q(DVec3::new(6.0, -3.0, 0.0))), Pick::Nothing);
    // Geometry outside the context is not selectable.
    let outside = [Other { clips: Vec::new(), mesh: std::sync::Arc::new(comp.clone()), to_local: t, instance: None }];
    let cursor = v.project(DVec3::new(2.5, 0.5, 1.0)).unwrap();
    let qo = Query {
        show_hidden: false,
        clips: Vec::new(),
        axes: Default::default(),
        mesh: &empty,
        view: &v,
        cursor,
        from: None,
        lock: None,
        hints: &[],
        scale: 1.0,
        others: &outside,
        accel: None,
        guides: &[],
    };
    assert_eq!(pick(&qo), Pick::Outside);
}

#[test]
fn guides_snap_and_pick() {
    let m = Mesh::new();
    let v = view();
    let g = [
        (rysmo_mesh::GuideId(5), SnapGuide::Line { origin: DVec3::new(0.0, -1.0, 0.0), dir: DVec3::X }),
        (rysmo_mesh::GuideId(6), SnapGuide::Point(DVec3::new(1.0, 2.0, 0.0))),
    ];
    let q = |at: DVec3| {
        let cursor = v.project(at).unwrap();
        Query {
            show_hidden: false,
            clips: Vec::new(),
            axes: Default::default(),
            mesh: &m,
            view: &v,
            cursor,
            from: None,
            lock: None,
            hints: &[],
            scale: 1.0,
            others: &[],
            accel: None,
            guides: &g,
        }
    };
    let on = infer(&q(DVec3::new(3.0, -1.0, 0.0)));
    assert_eq!(on.kind, Kind::OnGuide);
    assert_eq!(on.kind.tooltip(), "On Line");
    let pt = infer(&q(DVec3::new(1.0, 2.0, 0.0)));
    assert_eq!(pt.kind, Kind::GuidePoint);
    assert_eq!(pick(&q(DVec3::new(1.0, 2.0, 0.0))), Pick::Element(rysmo_mesh::Element::Guide(rysmo_mesh::GuideId(6))));
}

#[test]
fn soft_edges_do_not_snap() {
    let mut m = unit_box();
    let all: Vec<_> = m.edges().map(|(e, _)| e).collect();
    m.set_edge_flags(&all, Some(true), Some(true), None);
    let v = view();
    let i = query(&m, &v, DVec3::new(0.2, 0.0, 1.0), None, &[]);
    assert_ne!(i.kind, Kind::OnEdge);
    assert_ne!(i.kind, Kind::Midpoint);
}

#[test]
fn custom_axes_origin_axis_and_shift_lock_follow_the_frame() {
    let m = Mesh::new();
    let v = view();
    let axes =
        rysmo_math::DrawingAxes::new(DVec3::new(2.0, 2.0, 0.0), DVec3::new(1.0, 1.0, 0.0), DVec3::new(-1.0, 1.0, 0.0))
            .unwrap();
    let origin = axes.origin;
    let point = origin + axes.x;
    let mut q = Query {
        show_hidden: false,
        clips: Vec::new(),
        axes,
        mesh: &m,
        view: &v,
        cursor: v.project(point).unwrap(),
        from: Some(origin),
        lock: None,
        hints: &[],
        scale: 1.0,
        others: &[],
        accel: None,
        guides: &[],
    };
    let inf = infer(&q);
    assert_eq!(inf.kind, Kind::OnAxis(Axis::X));
    let lock = inf.lock_for(Some(origin), &m).unwrap();
    let Lock::Line { dir, .. } = lock else { panic!("axis lock") };
    assert!(dir.cross(axes.x).length() < 1e-7);
    q.from = None;
    q.cursor = v.project(origin).unwrap();
    assert_eq!(infer(&q).kind, Kind::Origin);
}

#[test]
fn overlapping_edge_pick_prefers_front_depth_in_either_source_order() {
    let mut line = Mesh::new();
    line.add_lines(&[(DVec3::X * -2., DVec3::X * 2.)], None).unwrap();
    let empty = Mesh::new();
    let mut camera = OrbitCamera { parallel: true, ..Default::default() };
    camera.set_standard_view(rysmo_math::StandardView::Top);
    let view = camera.view(DVec2::new(800., 600.));
    let front = rysmo_mesh::InstanceId(202);
    let back = rysmo_mesh::InstanceId(101);
    let mut others = [
        Other {
            clips: Vec::new(),
            mesh: std::sync::Arc::new(line.clone()),
            to_local: rysmo_math::DMat4::IDENTITY,
            instance: Some(back),
        },
        Other {
            clips: Vec::new(),
            mesh: std::sync::Arc::new(line.clone()),
            to_local: rysmo_math::DMat4::from_translation(DVec3::Z * 2.),
            instance: Some(front),
        },
    ];
    for reverse in [false, true] {
        if reverse {
            others.reverse();
        }
        let query = Query {
            show_hidden: false,
            clips: Vec::new(),
            axes: Default::default(),
            mesh: &empty,
            view: &view,
            cursor: view.project(DVec3::Z * 2.).unwrap(),
            from: None,
            lock: None,
            hints: &[],
            scale: 1.,
            others: &others,
            accel: None,
            guides: &[],
        };
        assert_eq!(pick(&query), Pick::Element(Element::Instance(front)));
    }
}

#[test]
fn section_cut_faces_do_not_occlude_remaining_faces() {
    let mut mesh = Mesh::new();
    for z in [0., 2.] {
        let points = [DVec3::new(0., 0., z), DVec3::new(2., 0., z), DVec3::new(2., 2., z), DVec3::new(0., 2., z)];
        mesh.add_lines(&(0..4).map(|i| (points[i], points[(i + 1) % 4])).collect::<Vec<_>>(), Some(DVec3::Z)).unwrap();
    }
    let rear = mesh.faces().find(|(id, _)| mesh.face_contains(*id, DVec3::new(1., 1., 0.))).unwrap().0;
    let mut camera = OrbitCamera::default();
    camera.set_standard_view(rysmo_math::StandardView::Top);
    camera.frame(DVec3::ZERO, DVec3::new(2., 2., 2.));
    let view = camera.view(DVec2::new(800., 600.));
    let mut query = Query::simple(&mesh, &view, view.project(DVec3::new(1., 1., 0.)).unwrap(), 1.);
    query.clips.push(Plane::new(DVec3::Z, DVec3::Z));
    assert_eq!(pick(&query), Pick::Element(Element::Face(rear)));
}

#[test]
fn hidden_faces_and_edges_are_pickable_only_in_hidden_geometry_view() {
    let mut mesh = Mesh::new();
    let points = [DVec3::ZERO, DVec3::X * 2., DVec3::new(2., 2., 0.), DVec3::Y * 2.];
    let lines: Vec<_> = (0..4).map(|i| (points[i], points[(i + 1) % 4])).collect();
    mesh.add_lines(&lines, None).unwrap();
    let face = mesh.faces().next().unwrap().0;
    mesh.face_mut(face).unwrap().hidden = true;
    let edges: Vec<_> = mesh.edges().map(|(id, _)| id).collect();
    mesh.set_edge_flags(&edges, None, None, Some(true));
    let view = view();
    let cursor = view.project(DVec3::new(1., 1., 0.)).unwrap();
    let mut query = Query::simple(&mesh, &view, cursor, 1.);
    assert_eq!(pick(&query), Pick::Nothing);
    query.show_hidden = true;
    assert_eq!(pick(&query), Pick::Element(Element::Face(face)));
}

#[test]
fn acquired_rotated_edges_supply_parallel_perpendicular_and_shift_locks() {
    let mut m = Mesh::new();
    m.add_lines(&[(DVec3::ZERO, DVec3::new(1., 1., 0.))], None).unwrap();
    let v = view();
    for (target, kind) in [(DVec3::new(2., 2., 0.), Kind::Parallel), (DVec3::new(-1., 1., 0.), Kind::Perpendicular)] {
        let inf = query(&m, &v, target, Some(DVec3::ZERO), &[]);
        assert_eq!(inf.kind, kind);
        assert!(inf.point.distance(target) < 1e-8);
        assert!(matches!(inf.lock_for(Some(DVec3::ZERO), &m), Some(Lock::Line { axis: None, .. })));
    }
    let endpoint = query(&m, &v, DVec3::new(1., 1., 0.), Some(DVec3::ZERO), &[]);
    assert_eq!(endpoint.kind, Kind::Endpoint);
}

#[test]
fn unacquired_hidden_or_clipped_edges_do_not_supply_direction_inferences() {
    let mut m = Mesh::new();
    m.add_lines(&[(DVec3::ZERO, DVec3::new(1., 1., 0.))], None).unwrap();
    let v = view();
    let from = DVec3::new(0., -1., 0.);
    let target = DVec3::new(2., 1., 0.);
    assert_ne!(query(&m, &v, target, Some(from), &[]).kind, Kind::Parallel);
    assert_eq!(query(&m, &v, target, Some(from), &[DVec3::ZERO]).kind, Kind::Parallel);
    let ids: Vec<_> = m.edges().map(|(id, _)| id).collect();
    m.set_edge_flags(&ids, None, None, Some(true));
    assert_ne!(query(&m, &v, target, Some(from), &[DVec3::ZERO]).kind, Kind::Parallel);
}

#[test]
fn measured_guide_segment_is_pickable_only_between_its_endpoints() {
    let mesh = Mesh::new();
    let view = view();
    let id = rysmo_mesh::GuideId(100);
    let guides = [(id, SnapGuide::Segment { start: DVec3::new(-1., 0., 0.), point: DVec3::new(1., 0., 0.) })];
    let mut q = Query::simple(&mesh, &view, view.project(DVec3::new(0.4, 0., 0.)).unwrap(), 1.);
    q.guides = &guides;
    assert_eq!(pick(&q), Pick::Element(Element::Guide(id)));
    q.cursor = view.project(DVec3::new(2., 0., 0.)).unwrap();
    assert_ne!(pick(&q), Pick::Element(Element::Guide(id)));
    q.cursor = view.project(DVec3::new(1., 0., 0.)).unwrap();
    assert_eq!(infer(&q).kind, Kind::GuidePoint);
}

fn closed(corners: [DVec3; 4]) -> Vec<(DVec3, DVec3)> {
    (0..4).map(|k| (corners[k], corners[(k + 1) % 4])).collect()
}

/// Trees change how much of the model a query visits, never what it finds.
#[test]
fn accelerated_queries_find_what_a_full_scan_finds() {
    let mut mesh = Mesh::new();
    let mut part = Mesh::new();
    for k in 0..6 {
        let at = DVec3::new(k as f64 * 2., (k % 3) as f64, 0.);
        let z = k as f64 * 0.25;
        let corners = [(0., 0.), (1.5, 0.), (1.5, 1.5), (0., 1.5)].map(|(x, y)| at + DVec3::new(x, y, z));
        mesh.add_lines(&closed(corners), None).unwrap();
    }
    part.add_lines(&closed([DVec3::ZERO, DVec3::X, DVec3::X + DVec3::Y, DVec3::Y]), None).unwrap();
    let id = |k| Some(rysmo_mesh::InstanceId(k));
    let place = |x: f64, y: f64| rysmo_math::DMat4::from_translation(DVec3::new(x, y, 1.));
    let placements = [(id(1), place(1., 1.)), (id(2), place(5., 2.)), (None, place(9., 0.))];
    let others: Vec<_> = placements
        .iter()
        .map(|(instance, to_local)| Other {
            clips: Vec::new(),
            mesh: std::sync::Arc::new(part.clone()),
            to_local: *to_local,
            instance: *instance,
        })
        .collect();
    let index = std::sync::Arc::new(MeshIndex::new(&part));
    let accel = Accel::new(
        std::sync::Arc::new(MeshIndex::new(&mesh)),
        placements.iter().map(|(_, to_local)| (index.clone(), *to_local)).collect(),
    );
    // An index brought up to date must act like a new one.
    let mut edited = mesh.clone();
    let faces: Vec<_> = edited.faces().map(|(id, _)| rysmo_mesh::Element::Face(id)).collect();
    edited.move_elements(&faces[..2], DVec3::Z).unwrap();
    edited
        .add_lines(&closed([DVec3::Y * 5., DVec3::new(1., 5., 0.), DVec3::new(1., 6., 0.), DVec3::Y * 6.]), None)
        .unwrap();
    let updated = Accel::new(
        std::sync::Arc::new(MeshIndex::new(&edited)),
        placements.iter().map(|(_, to_local)| (index.clone(), *to_local)).collect(),
    );
    let camera = rysmo_math::OrbitCamera {
        target: DVec3::new(6., 1., 0.),
        distance: 16.,
        yaw: -0.8,
        pitch: 0.7,
        fov_y: 0.8,
        parallel: false,
        eye_base_z: 0.,
        roll: 0.,
    };
    let view = camera.view(DVec2::new(600., 400.));
    let hints = [DVec3::new(2., 0., 0.25)];
    let mut checked = 0;
    for x in (0..600).step_by(9) {
        for y in (0..400).step_by(9) {
            for from in [None, Some(DVec3::new(0., 0., 0.))] {
                let query = |accel| Query {
                    show_hidden: false,
                    clips: Vec::new(),
                    axes: Default::default(),
                    mesh: &mesh,
                    view: &view,
                    cursor: DVec2::new(x as f64, y as f64),
                    from,
                    lock: None,
                    hints: &hints,
                    scale: 1.0,
                    others: &others,
                    accel,
                    guides: &[],
                };
                let (full, fast) = (query(None), query(Some(&accel)));
                assert_eq!(pick(&full), pick(&fast), "pick at {x}, {y}");
                assert_eq!(infer(&full), infer(&fast), "infer at {x}, {y}");
                let (full, fast) =
                    (Query { mesh: &edited, ..query(None) }, Query { mesh: &edited, ..query(Some(&updated)) });
                assert_eq!(pick(&full), pick(&fast), "updated pick at {x}, {y}");
                assert_eq!(infer(&full), infer(&fast), "updated infer at {x}, {y}");
                checked += 1;
            }
        }
    }
    assert!(checked > 1000);
}

#[test]
fn a_hidden_point_does_not_take_the_place_of_a_visible_one() {
    let mut mesh = Mesh::new();
    let top = [(0., 0.), (2., 0.), (2., 2.), (0., 2.)].map(|(x, y)| DVec3::new(x, y, 2.));
    mesh.add_lines(&closed(top), None).unwrap();
    let mut camera = OrbitCamera { parallel: true, ..Default::default() };
    camera.set_standard_view(rysmo_math::StandardView::Top);
    camera.frame(DVec3::ZERO, DVec3::splat(2.));
    let view = camera.view(DVec2::new(800., 600.));
    let near = view.pixel_size_at(top[0]) * 4.;
    let below = DVec3::new(near, near, 0.);
    mesh.add_lines(&[(below, DVec3::new(1.3, 0.9, 0.))], None).unwrap();
    let i = query(&mesh, &view, below, None, &[]);
    assert_eq!(i.kind, Kind::Endpoint);
    assert!(i.point.distance(top[0]) < 1e-9, "{}", i.point);
}

#[test]
fn a_lock_taken_on_a_locked_axis_keeps_its_direction() {
    let m = unit_box();
    let v = view();
    let origin = DVec3::new(3.0, 0.0, 0.0);
    let locked = |at: DVec3| {
        let mut q = Query::simple(&m, &v, v.project(at).unwrap(), 1.0);
        q.from = Some(origin);
        q.lock = Some(Lock::Line { origin, dir: DVec3::Z, axis: Some(Axis::Z) });
        infer(&q).lock_for(Some(origin), &m)
    };
    // Beside the axis, at the height of the box.
    let Some(Lock::Line { dir, .. }) = locked(DVec3::new(1.0, 0.0, 1.0)) else { panic!("a line lock") };
    assert!(dir.distance(DVec3::Z) < 1e-9, "{dir}");
    // A corner level with the start gives no direction at all.
    assert_eq!(locked(DVec3::new(1.0, 0.0, 0.0)), None);
}

#[test]
fn a_plane_lock_above_the_horizon_stays_on_the_plane_near_the_start() {
    let m = Mesh::new();
    let v = view();
    let from = DVec3::new(1.0, 2.0, 0.0);
    let mut q = Query::simple(&m, &v, DVec2::new(400.0, -3000.0), 1.0);
    q.from = Some(from);
    q.lock = Some(Lock::Plane(Plane::new(DVec3::Z, DVec3::ZERO)));
    assert!(infer(&q).point.distance(from) < 1e-9);
}
