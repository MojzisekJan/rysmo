//! Regeneration with semantic-part paint retention and planar architectural fitting.
use crate::{CommandError, DefinitionId, Document, FaceId, InstanceId, Mesh, parametric::Spec};
use rysmo_math::{DMat4, DVec3, EPS};
use std::collections::{BTreeMap, BTreeSet};
fn invalid(message: &str) -> CommandError {
    CommandError::Invalid(message.into())
}
fn key(mesh: &Mesh, face: FaceId) -> Vec<Vec<[i64; 3]>> {
    mesh.face(face)
        .unwrap()
        .loops()
        .map(|ring| {
            let mut points: Vec<_> =
                ring.iter().map(|id| mesh.pos(*id).to_array().map(|n| (n / (EPS * 0.1)).round() as i64)).collect();
            points.sort();
            points
        })
        .collect()
}
fn roles(spec: &Spec, mesh: &Mesh) -> BTreeMap<(String, usize), FaceId> {
    let mut remaining: BTreeSet<_> = mesh.faces().map(|(id, _)| id).collect();
    let mut index = 0;
    let mut result = BTreeMap::new();
    while let Some(seed) = remaining.pop_first() {
        let mut queue = vec![seed];
        let mut shell = BTreeSet::from([seed]);
        while let Some(face) = queue.pop() {
            for edge in mesh.face_edges(face) {
                for neighbor in mesh.faces_of_edge(edge) {
                    if remaining.remove(&neighbor) {
                        shell.insert(neighbor);
                        queue.push(neighbor);
                    }
                }
            }
        }
        let role = match spec {
            Spec::Window { columns, .. } if index == 0 => "frame".into(),
            Spec::Window { columns, .. } if index < *columns as usize => format!("mullion:{}", index - 1),
            Spec::Window { columns, .. } => format!("pane:{}", index - *columns as usize),
            Spec::Door { .. } => {
                if index == 0 {
                    "frame".into()
                } else {
                    "leaf".into()
                }
            }
            Spec::Stairs { .. } => "stairs".into(),
        };
        for (face_index, face) in shell.into_iter().enumerate() {
            result.insert((role.clone(), face_index), face);
        }
        index += 1;
    }
    result
}
/// Preserve paint by generated part/face rather than unrelated regenerated global IDs.
pub fn regenerate(previous: &Spec, painted: &Mesh, next: &Spec) -> Result<Mesh, CommandError> {
    if std::mem::discriminant(previous) != std::mem::discriminant(next) {
        return Err(invalid("Change component type by creating a new component"));
    }
    if !previous.matches_geometry(painted).map_err(CommandError::Invalid)? {
        return Err(invalid("Component geometry was edited manually; regeneration would replace those edits"));
    }
    let expected = previous.mesh().map_err(CommandError::Invalid)?;
    let mut result = next.mesh().map_err(CommandError::Invalid)?;
    let actual: BTreeMap<_, _> = painted.faces().map(|(id, _)| (key(painted, id), id)).collect();
    let old = roles(previous, &expected);
    let new = roles(next, &result);
    let uniform = painted
        .faces()
        .next()
        .map(|(_, f)| (f.material, f.back_material, f.uv, f.hidden))
        .filter(|paint| painted.faces().all(|(_, f)| (f.material, f.back_material, f.uv, f.hidden) == *paint));
    if matches!((previous,next),(Spec::Stairs {steps:a,..},Spec::Stairs {steps:b,..}) if a!=b) && uniform.is_none() {
        return Err(invalid(
            "Changing stair count with individual face paint is ambiguous; apply a uniform material first",
        ));
    }
    for (role, target) in new {
        let source = old.get(&role).and_then(|id| actual.get(&key(&expected, *id))).and_then(|id| painted.face(*id));
        let paint = source.map(|f| (f.material, f.back_material, f.uv, f.hidden)).or(uniform);
        if let Some((material, back_material, uv, hidden)) = paint {
            let face = result.face_mut(target).unwrap();
            face.material = material;
            face.back_material = back_material;
            face.uv = uv;
            face.hidden = hidden;
        }
    }
    Ok(result)
}
/// Fit a window/door's local X/Z rectangle to one editable planar rectangle.
pub fn fit(
    doc: &Document,
    owner: Option<DefinitionId>,
    instance: InstanceId,
    face: FaceId,
) -> Result<(Spec, DMat4), CommandError> {
    let active = doc.def(owner).ok_or_else(|| invalid("Missing fitting context"))?;
    let occurrence = active.instances.get(&instance).ok_or_else(|| invalid("Choose one architectural component"))?;
    let mut spec = doc
        .definitions
        .get(&occurrence.definition)
        .and_then(|d| d.parametric.clone())
        .ok_or_else(|| invalid("Choose a parametric window or door"))?;
    let target = active.mesh.face(face).ok_or_else(|| invalid("Choose one rectangular target face"))?;
    if target.hidden
        || !target.holes.is_empty()
        || target.outer.len() != 4
        || active.mesh.face_edges(face).iter().any(|id| active.mesh.edge(*id).is_some_and(|edge| edge.procedural))
    {
        return Err(invalid("Choose an editable rectangular face without holes"));
    }
    let normal = active.mesh.face_normal(face).ok_or_else(|| invalid("Invalid target plane"))?;
    let points = active.mesh.loop_points(&target.outer);
    let mut vertical = DVec3::Z - normal * normal.z;
    if vertical.length() < EPS {
        vertical = points[3] - points[0];
    }
    // Use an actual rectangle edge, so in-plane rotation does not become a
    // bounding-box resize. Prefer the edge closest to projected world up.
    let vertical = vertical.normalize();
    let mut v = (0..points.len())
        .filter_map(|i| (points[(i + 1) % points.len()] - points[i]).try_normalize())
        .max_by(|a, b| a.dot(vertical).abs().total_cmp(&b.dot(vertical).abs()))
        .ok_or_else(|| invalid("Target rectangle has a degenerate edge"))?;
    if v.dot(vertical) < 0. {
        v = -v;
    }
    let u = v.cross(normal).normalize();
    let ranges = |axis: DVec3| {
        points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
            let n = p.dot(axis);
            (lo.min(n), hi.max(n))
        })
    };
    let (x0, x1) = ranges(u);
    let (z0, z1) = ranges(v);
    let width = x1 - x0;
    let height = z1 - z0;
    if points.iter().any(|p| {
        let x = p.dot(u);
        let z = p.dot(v);
        !((x - x0).abs() < EPS || (x - x1).abs() < EPS) || !((z - z0).abs() < EPS || (z - z1).abs() < EPS)
    }) {
        return Err(invalid("Target must be an orthogonal rectangle"));
    }
    match &mut spec {
        Spec::Window { width: w, height: h, .. } | Spec::Door { width: w, height: h, .. } => {
            *w = width;
            *h = height;
        }
        _ => return Err(invalid("Planar fitting is available for windows and doors")),
    }
    spec.validate().map_err(CommandError::Invalid)?;
    let origin = u * x0 + v * z0 + normal * points[0].dot(normal);
    Ok((spec, DMat4::from_cols(u.extend(0.), (-normal).extend(0.), v.extend(0.), origin.extend(1.))))
}

/// Attach at native parameter dimensions, centred on a rectangular host.
/// The outer command validates the opening against all other attached components.
pub fn attachment(
    doc: &Document,
    owner: Option<DefinitionId>,
    instance: InstanceId,
    face: FaceId,
) -> Result<DMat4, CommandError> {
    let active = doc.def(owner).ok_or_else(|| invalid("Missing attachment context"))?;
    let item = active.instances.get(&instance).ok_or_else(|| invalid("Choose one architectural component"))?;
    if item.hidden || !doc.tag_visible(item.tag) {
        return Err(invalid("Reveal the component before attaching it"));
    }
    let linear = rysmo_math::DMat3::from_mat4(item.transform);
    let axes = [linear.x_axis, linear.y_axis, linear.z_axis];
    if !linear.is_finite()
        || (linear.determinant() - 1.).abs() > 1e-7
        || axes.iter().any(|axis| (axis.length_squared() - 1.).abs() > 1e-7)
        || axes[0].dot(axes[1]).abs() > 1e-7
        || axes[0].dot(axes[2]).abs() > 1e-7
        || axes[1].dot(axes[2]).abs() > 1e-7
    {
        return Err(invalid(
            "Attachment uses local parameter dimensions; reset instance scale and mirroring before attaching",
        ));
    }
    let source = doc.definitions.get(&item.definition).and_then(|d| d.parametric.as_ref());
    let Some(Spec::Window { width, height, .. } | Spec::Door { width, height, .. }) = source else {
        return Err(invalid("Attach a parametric window or door"));
    };
    let (fitted, mut transform) = fit(doc, owner, instance, face)?;
    let (Spec::Window { width: host_width, height: host_height, .. }
    | Spec::Door { width: host_width, height: host_height, .. }) = fitted
    else {
        unreachable!()
    };
    let origin = transform.transform_point3(DVec3::new((host_width - width) * 0.5, 0., (host_height - height) * 0.5));
    transform.w_axis = origin.extend(1.);
    Ok(transform)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Command, Editor, Element, MaterialId};
    #[test]
    fn resizing_and_changing_panes_retains_semantic_part_paint() {
        let previous = Spec::default();
        let mut mesh = previous.mesh().unwrap();
        for ((role, _), face) in roles(&previous, &mesh) {
            mesh.face_mut(face).unwrap().material = Some(MaterialId(if role == "frame" {
                11
            } else if role == "pane:0" {
                12
            } else {
                13
            }));
        }
        let next = Spec::Window { width: 2., height: 2.1, depth: 0.2, frame: 0.07, columns: 3 };
        let result = regenerate(&previous, &mesh, &next).unwrap();
        for ((role, _), face) in roles(&next, &result) {
            if role == "frame" {
                assert_eq!(result.face(face).unwrap().material, Some(MaterialId(11)));
            }
            if role == "pane:0" {
                assert_eq!(result.face(face).unwrap().material, Some(MaterialId(12)));
            }
            if role == "pane:2" {
                assert_eq!(result.face(face).unwrap().material, None);
            }
        }
    }
    #[test]
    fn architectural_fit_is_atomic_unique_and_undoable() {
        let spec = Spec::default();
        let mut e = Editor::with_document(spec.document().unwrap());
        let instance = *e.doc().root.instances.keys().next().unwrap();
        let original_definition = e.doc().root.instances[&instance].definition;
        let out = e
            .apply(Command::DrawRectangle {
                corner: DVec3::new(5., 0., 0.),
                u: DVec3::X * 3.,
                v: DVec3::Z * 2.,
                facing: None,
            })
            .unwrap();
        let face = out.created.iter().find_map(|e| if let Element::Face(id) = e { Some(*id) } else { None }).unwrap();
        let before = e.doc().clone();
        e.apply(Command::FitParametric { instance, face, make_unique: true }).unwrap();
        let occurrence = &e.doc().root.instances[&instance];
        assert_ne!(occurrence.definition, original_definition);
        let fitted = e.doc().definitions[&occurrence.definition].parametric.as_ref().unwrap();
        assert!(matches!(fitted,Spec::Window {width,height,..} if (*width-3.).abs()<1e-9 && (*height-2.).abs()<1e-9));
        assert!(occurrence.transform.transform_point3(DVec3::ZERO).distance(DVec3::new(5., 0., 0.)) < 1e-9);
        e.undo();
        assert_eq!(e.doc(), &before);
    }

    #[test]
    fn rotated_rectangle_fit_matches_all_four_target_corners() {
        for rotation in [0.23, 0.61, -0.47] {
            let mut e = Editor::with_document(Spec::default().document().unwrap());
            let instance = *e.doc().root.instances.keys().next().unwrap();
            let rotation = DMat4::from_rotation_y(rotation);
            let corner = DVec3::new(5., 2., 3.);
            let u = rotation.transform_vector3(DVec3::X * 3.);
            let v = rotation.transform_vector3(DVec3::Z * 2.);
            let made = e.apply(Command::DrawRectangle { corner, u, v, facing: None }).unwrap();
            let face =
                made.created.iter().find_map(|e| if let Element::Face(id) = e { Some(*id) } else { None }).unwrap();
            let (spec, transform) = fit(e.doc(), None, instance, face).unwrap();
            let Spec::Window { width, height, .. } = spec else { panic!() };
            assert!((width - 3.).abs() < 1e-9 && (height - 2.).abs() < 1e-9);
            let expected = [corner, corner + u, corner + v, corner + u + v];
            for p in [DVec3::ZERO, DVec3::X * width, DVec3::Z * height, DVec3::new(width, 0., height)] {
                assert!(expected.iter().any(|target| target.distance(transform.transform_point3(p)) < 1e-9));
            }
        }
    }

    #[test]
    fn single_instance_regeneration_is_one_transaction_and_keeps_other_copies() {
        let mut e = Editor::with_document(Spec::default().document().unwrap());
        let instance = *e.doc().root.instances.keys().next().unwrap();
        let definition = e.doc().root.instances[&instance].definition;
        e.apply(Command::Copy { elements: vec![Element::Instance(instance)], offset: DVec3::X * 4., copies: 1 })
            .unwrap();
        let before = e.doc().clone();
        let depth = e.undo_depth();
        let next = Spec::Window { width: 2.5, height: 1.4, depth: 0.12, frame: 0.06, columns: 2 };
        e.apply(Command::SetInstanceParametric { instance, spec: next.clone() }).unwrap();
        let unique = e.doc().root.instances[&instance].definition;
        assert_ne!(unique, definition);
        assert_eq!(e.doc().definitions[&definition], before.definitions[&definition]);
        assert_eq!(e.doc().definitions[&unique].parametric, Some(next));
        for (id, item) in &before.root.instances {
            if *id != instance {
                assert_eq!(&e.doc().root.instances[id], item);
            }
        }
        let mut changed = e.doc().root.instances[&instance].clone();
        changed.definition = definition;
        assert_eq!(changed, before.root.instances[&instance]);
        let after = e.doc().clone();
        assert_eq!(e.undo_depth(), depth + 1);
        e.undo();
        assert_eq!(e.doc(), &before);
        e.redo();
        assert_eq!(e.doc(), &after);
    }

    #[test]
    fn unchanged_instance_parameters_do_not_create_definitions_or_history() {
        let mut e = Editor::with_document(Spec::default().document().unwrap());
        let instance = *e.doc().root.instances.keys().next().unwrap();
        e.apply(Command::Copy { elements: vec![Element::Instance(instance)], offset: DVec3::X * 4., copies: 1 })
            .unwrap();
        let before = e.doc().clone();
        let depth = e.undo_depth();
        let revision = e.content_revision();
        assert!(!e.apply(Command::SetInstanceParametric { instance, spec: Spec::default() }).unwrap().changed);
        assert_eq!(e.doc(), &before);
        assert_eq!(e.undo_depth(), depth);
        assert_eq!(e.content_revision(), revision);
    }

    #[test]
    fn instance_regeneration_failure_rolls_back_unique_copy_and_ids() {
        let mut e = Editor::with_document(Spec::default().document().unwrap());
        let instance = *e.doc().root.instances.keys().next().unwrap();
        e.apply(Command::Copy { elements: vec![Element::Instance(instance)], offset: DVec3::X * 4., copies: 1 })
            .unwrap();
        let mut doc = e.doc().clone();
        let definition = doc.root.instances[&instance].definition;
        doc.def_mut(Some(definition)).unwrap().mesh.map_all(|p| p + DVec3::X);
        let mut e = Editor::with_document(doc);
        let before = e.doc().clone();
        let next = Spec::Window { width: 2., height: 2., depth: 0.12, frame: 0.06, columns: 2 };
        assert!(e.apply(Command::SetInstanceParametric { instance, spec: next }).is_err());
        assert_eq!(e.doc(), &before);
        assert_eq!(e.undo_depth(), 0);
        assert!(!e.is_dirty());
    }

    fn attachment_fixture() -> (Editor, InstanceId, FaceId) {
        let mut e = Editor::with_document(Spec::default().document().unwrap());
        let instance = *e.doc().root.instances.keys().next().unwrap();
        e.apply(Command::Copy { elements: vec![Element::Instance(instance)], offset: DVec3::X * 10., copies: 1 })
            .unwrap();
        let made = e
            .apply(Command::DrawRectangle {
                corner: DVec3::new(0., 2., 0.),
                u: DVec3::X * 6.,
                v: DVec3::Z * 5.,
                facing: None,
            })
            .unwrap();
        let face = made.created.iter().find_map(|e| if let Element::Face(id) = e { Some(*id) } else { None }).unwrap();
        (e, instance, face)
    }

    #[test]
    fn attachment_cuts_only_the_host_and_undo_restores_metadata_and_shared_geometry() {
        let (mut e, instance, face) = attachment_fixture();
        let before = e.doc().clone();
        let old_definition = before.root.instances[&instance].definition;
        let depth = e.undo_depth();
        e.apply(Command::AttachParametric { instance, face }).unwrap();
        assert_eq!(e.undo_depth(), depth + 1);
        let attached = &e.doc().root.instances[&instance];
        assert_eq!(attached.glued_to, Some(face));
        assert_ne!(attached.definition, old_definition);
        assert_eq!(e.doc().definitions[&old_definition], before.definitions[&old_definition]);
        assert_eq!(
            e.doc().definitions[&attached.definition].mesh.face_count(),
            before.definitions[&old_definition].mesh.face_count()
        );
        assert_eq!(e.doc().root.mesh, before.root.mesh);
        assert!((e.doc().effective_mesh(None).face_area(face) - (30. - 1.2 * 1.4)).abs() < 1e-8);
        let centre = attached.transform.transform_point3(DVec3::new(0.6, 0., 0.7));
        assert!(centre.distance(DVec3::new(3., 2., 2.5)) < 1e-9);
        let after = e.doc().clone();
        e.undo();
        assert_eq!(e.doc(), &before);
        e.redo();
        assert_eq!(e.doc(), &after);
        e.apply(Command::UnglueInstances { instances: vec![instance] }).unwrap();
        assert!((e.doc().effective_mesh(None).face_area(face) - 30.).abs() < 1e-9);
    }

    #[test]
    fn resizing_attached_instance_updates_opening_and_rejects_outside_host_atomically() {
        let (mut e, instance, face) = attachment_fixture();
        e.apply(Command::AttachParametric { instance, face }).unwrap();
        let definition = e.doc().root.instances[&instance].definition;
        let definitions = e.doc().definitions.len();
        let resized = Spec::Window { width: 2., height: 1.6, depth: 0.12, frame: 0.06, columns: 2 };
        e.apply(Command::SetInstanceParametric { instance, spec: resized }).unwrap();
        assert_eq!(e.doc().root.instances[&instance].definition, definition);
        assert_eq!(e.doc().definitions.len(), definitions);
        assert!((e.doc().effective_mesh(None).face_area(face) - (30. - 3.2)).abs() < 1e-8);
        let before = e.doc().clone();
        let depth = e.undo_depth();
        let oversized = Spec::Window { width: 10., height: 1.6, depth: 0.12, frame: 0.06, columns: 2 };
        assert!(e.apply(Command::SetInstanceParametric { instance, spec: oversized }).is_err());
        assert_eq!(e.doc(), &before);
        assert_eq!(e.undo_depth(), depth);
    }

    #[test]
    fn overlapping_attachment_and_scaled_instance_are_rejected_without_changes() {
        let (mut e, instance, face) = attachment_fixture();
        let other = *e.doc().root.instances.keys().find(|id| **id != instance).unwrap();
        e.apply(Command::AttachParametric { instance, face }).unwrap();
        let before = e.doc().clone();
        let depth = e.undo_depth();
        assert!(e.apply(Command::AttachParametric { instance: other, face }).is_err());
        assert_eq!(e.doc(), &before);
        assert_eq!(e.undo_depth(), depth);
        for factors in [DVec3::splat(2.), DVec3::new(-1., 1., 1.)] {
            let (mut e, instance, face) = attachment_fixture();
            e.apply(Command::Scale { elements: vec![Element::Instance(instance)], origin: DVec3::ZERO, factors })
                .unwrap();
            let before = e.doc().clone();
            assert!(e.apply(Command::AttachParametric { instance, face }).is_err());
            assert_eq!(e.doc(), &before);
        }
    }

    #[test]
    fn nested_instance_editing_separates_the_child_but_preserves_shared_parent_semantics() {
        let (mut e, _, _) = attachment_fixture();
        let elements = e
            .mesh()
            .faces()
            .map(|(id, _)| Element::Face(id))
            .chain(e.doc().root.instances.keys().map(|id| Element::Instance(*id)))
            .collect();
        let made = e.apply(Command::MakeComponent { elements, name: Some("Assembly".into()) }).unwrap();
        let Element::Instance(group) = made.created[0] else { panic!() };
        e.apply(Command::Copy { elements: vec![Element::Instance(group)], offset: DVec3::X * 20., copies: 1 }).unwrap();
        e.enter(group).unwrap();
        let owner = e.active_definition().unwrap();
        let child = *e.active().instances.keys().next().unwrap();
        let original = e.active().instances[&child].definition;
        let face = e.mesh().faces().next().unwrap().0;
        let before = e.doc().clone();
        e.apply(Command::AttachParametric { instance: child, face }).unwrap();
        assert_eq!(e.doc().instance_count(owner), 2);
        assert_ne!(e.active().instances[&child].definition, original);
        assert_eq!(e.active().instances[&child].glued_to, Some(face));
        assert!((e.doc().effective_mesh(Some(owner)).face_area(face) - (30. - 1.2 * 1.4)).abs() < 1e-8);
        e.undo();
        assert_eq!(e.doc(), &before);
    }
}
