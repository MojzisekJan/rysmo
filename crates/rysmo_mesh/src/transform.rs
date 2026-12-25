//! Moving, rotating, scaling and copying geometry, with auto-fold, and
//! moving geometry between meshes (making groups and exploding them).

use rustc_hash::FxHashMap;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use rysmo_math::{DVec3, EPS, Plane, closest_on_segment, parallel, segment_intersection};

use crate::curves::on_segment;
use crate::ids::{EdgeId, Element, FaceId, MaterialId, VertexId};
use crate::mesh::{Edge, Face, Loop, Mesh, MeshError, SortedVertices};
use crate::region::canonical;
use crate::spatial::{Aabb, Bvh};

/// Display attributes preserved when an edge is copied into another mesh.
#[derive(Clone, Debug)]
struct EdgeAppearance {
    soft: bool,
    smooth: bool,
    hidden: bool,
    material: Option<MaterialId>,
}

#[derive(Clone, Debug)]
struct TemplateLine {
    /// Its ends in `Template::points`.
    ends: [u32; 2],
    /// How often the outlines of the template's faces run along it.
    sides: u32,
    curve: Option<u32>,
    appearance: EdgeAppearance,
}

#[derive(Clone, Debug)]
struct TemplateCurve {
    curve: crate::Curve,
    /// The template's lines that belong to it.
    lines: Vec<u32>,
}

#[derive(Clone, Debug)]
struct TemplateFace {
    /// Its loops in `Template::loops`, the outer one first.
    loops: Range<usize>,
    normal: DVec3,
    material: Option<MaterialId>,
    back_material: Option<MaterialId>,
    uv: Option<crate::TexturePlacement>,
    hidden: bool,
}

/// Geometry lifted out of a mesh so it can be stamped somewhere else, transformed.
#[derive(Clone, Debug, Default)]
pub struct Template {
    /// Every vertex once; the rest refers to them by index.
    points: Vec<DVec3>,
    lines: Vec<TemplateLine>,
    curves: Vec<TemplateCurve>,
    faces: Vec<TemplateFace>,
    /// Parts of `corners`, one for each loop.
    loops: Vec<Range<usize>>,
    corners: Vec<u32>,
}

impl Template {
    /// The edges and faces of `elements` (faces bring their edges).
    pub fn of(mesh: &Mesh, elements: &[Element]) -> Template {
        let mut faces = Vec::new();
        let mut along = Vec::new();
        let mut edges: Vec<(EdgeId, u32)> = Vec::new();
        for e in elements {
            match e {
                Element::Edge(id) if mesh.edges.contains_key(id) => edges.push((*id, 0)),
                Element::Face(id) if mesh.faces.contains_key(id) => {
                    along.clear();
                    mesh.face_edges_into(*id, &mut along);
                    edges.extend(along.iter().map(|edge| (*edge, 1)));
                    faces.push(*id);
                }
                _ => {}
            }
        }
        edges.sort_unstable();
        edges.dedup_by(|next, kept| {
            let same = next.0 == kept.0;
            if same {
                kept.1 += next.1;
            }
            same
        });

        let mut t = Template { lines: Vec::with_capacity(edges.len()), ..Template::default() };
        let mut slots: BTreeMap<_, u32> = edges.iter().filter_map(|(id, _)| Some((mesh.edges[id].curve?, 0))).collect();
        for (slot, (id, at)) in slots.iter_mut().enumerate() {
            *at = slot as u32;
            t.curves.push(TemplateCurve { curve: mesh.curves[id], lines: Vec::new() });
        }
        let mut places: FxHashMap<VertexId, u32> = FxHashMap::default();
        places.reserve(edges.len());
        for (id, sides) in edges {
            let edge = &mesh.edges[&id];
            let ends = edge.v.map(|v| {
                *places.entry(v).or_insert_with(|| {
                    t.points.push(mesh.pos(v));
                    t.points.len() as u32 - 1
                })
            });
            let curve = edge.curve.map(|id| slots[&id]);
            if let Some(curve) = curve {
                t.curves[curve as usize].lines.push(t.lines.len() as u32);
            }
            t.lines.push(TemplateLine {
                ends,
                sides,
                curve,
                appearance: EdgeAppearance {
                    soft: edge.soft,
                    smooth: edge.smooth,
                    hidden: edge.hidden,
                    material: edge.material,
                },
            });
        }
        if !slots.is_empty() {
            // Part of a circle or an arc is no longer one.
            let mut whole = vec![0; t.curves.len()];
            for curve in mesh.edges.values().filter_map(|edge| edge.curve) {
                if let Some(slot) = slots.get(&curve) {
                    whole[*slot as usize] += 1;
                }
            }
            for (curve, whole) in t.curves.iter_mut().zip(whole) {
                if curve.lines.len() != whole {
                    curve.curve.kind = crate::CurveKind::Polyline;
                }
            }
        }
        for id in faces {
            let f = &mesh.faces[&id];
            let first = t.loops.len();
            for l in f.loops() {
                let start = t.corners.len();
                t.corners.extend(l.iter().map(|v| places[v]));
                t.loops.push(start..t.corners.len());
            }
            t.faces.push(TemplateFace {
                loops: first..t.loops.len(),
                normal: mesh.face_normal(id).unwrap_or(DVec3::Z),
                material: f.material,
                back_material: f.back_material,
                uv: f.uv,
                hidden: f.hidden,
            });
        }
        t
    }

    /// Everything in a mesh.
    pub fn whole(mesh: &Mesh) -> Template {
        let all: Vec<Element> =
            mesh.edges.keys().map(|e| Element::Edge(*e)).chain(mesh.faces.keys().map(|f| Element::Face(*f))).collect();
        Template::of(mesh, &all)
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The loops of a face as indices of points, the outer one first.
    fn loops_of(&self, face: &TemplateFace) -> impl Iterator<Item = &[u32]> {
        self.loops[face.loops.clone()].iter().map(|l| &self.corners[l.clone()])
    }

    fn outer(&self, face: &TemplateFace) -> &[u32] {
        &self.corners[self.loops[face.loops.start].clone()]
    }

    fn holes(&self, face: &TemplateFace) -> impl Iterator<Item = &[u32]> {
        self.loops_of(face).skip(1)
    }

    /// Where the points land under `f`, unless one is not finite.
    fn placed(&self, f: impl Fn(DVec3) -> DVec3, placed: &mut Vec<DVec3>) -> bool {
        placed.clear();
        placed.extend(self.points.iter().map(|p| f(*p)));
        placed.iter().all(|p| p.is_finite())
    }

    /// Which way a face looks once `f` has moved it. Mapping the normal as a direction
    /// from the outline's centre keeps the copy facing the right side, mirror images
    /// included.
    fn facing(&self, face: &TemplateFace, f: &impl Fn(DVec3) -> DVec3) -> DVec3 {
        let outer = self.outer(face);
        let centre = outer.iter().map(|i| self.points[*i as usize]).sum::<DVec3>() / outer.len() as f64;
        f(centre + face.normal) - f(centre)
    }

    /// The connected pieces that are closed shells: every line has two faces of the
    /// template along it, so copying one cannot leave a loop for a new face to fill.
    pub(crate) fn shells(&self) -> Shells {
        let mut parent: Vec<u32> = (0..self.points.len() as u32).collect();
        fn find(parent: &mut [u32], mut v: u32) -> u32 {
            while parent[v as usize] != v {
                let next = parent[parent[v as usize] as usize];
                parent[v as usize] = next;
                v = next;
            }
            v
        }
        let mut join = |a: u32, b: u32| {
            let (a, b) = (find(&mut parent, a), find(&mut parent, b));
            // The lowest point stands for its piece.
            parent[a.max(b) as usize] = a.min(b);
        };
        for line in &self.lines {
            join(line.ends[0], line.ends[1]);
        }
        // Only the face joins its outline to its holes.
        for face in &self.faces {
            let first = self.outer(face)[0];
            for hole in self.holes(face) {
                join(first, hole[0]);
            }
        }
        for v in 0..parent.len() as u32 {
            parent[v as usize] = find(&mut parent, v);
        }
        let piece = |v: u32| parent[v as usize];

        let mut open = vec![false; self.points.len()];
        for line in self.lines.iter().filter(|line| line.sides < 2) {
            open[piece(line.ends[0]) as usize] = true;
        }
        let of_line = |line: u32| piece(self.lines[line as usize].ends[0]);
        for curve in &self.curves {
            let first = of_line(curve.lines[0]);
            if curve.lines.iter().any(|line| of_line(*line) != first) {
                for line in &curve.lines {
                    open[of_line(*line) as usize] = true;
                }
            }
        }

        let mut shells = Shells::default();
        // The number of each closed piece, in the order of their first points.
        const OPEN: u32 = u32::MAX;
        let mut numbers = vec![OPEN; self.points.len()];
        for v in 0..self.points.len() {
            if parent[v] == v as u32 && !open[v] {
                numbers[v] = shells.pieces.len() as u32;
                shells.pieces.push(Shell::default());
            }
        }
        let number = |v: u32| numbers[piece(v) as usize];
        let lines = self.lines.iter().map(|line| number(line.ends[0]));
        shells.lines = gather(&mut shells.pieces, lines, |shell| &mut shell.lines);
        let faces = self.faces.iter().map(|face| number(self.outer(face)[0]));
        shells.faces = gather(&mut shells.pieces, faces, |shell| &mut shell.faces);
        let curves = self.curves.iter().map(|curve| numbers[of_line(curve.lines[0]) as usize]);
        shells.curves = gather(&mut shells.pieces, curves, |shell| &mut shell.curves);
        return shells;

        /// Sorts the members of the pieces by piece, keeping their order inside each.
        fn gather(
            pieces: &mut [Shell],
            members: impl Iterator<Item = u32> + Clone,
            part: impl Fn(&mut Shell) -> &mut Range<usize>,
        ) -> Vec<u32> {
            for number in members.clone().filter(|number| *number != OPEN) {
                part(&mut pieces[number as usize]).end += 1;
            }
            let mut start = 0;
            for piece in pieces.iter_mut() {
                let part = part(piece);
                let count = part.end;
                *part = start..start;
                start += count;
            }
            let mut out = vec![0; start];
            for (member, number) in members.enumerate().filter(|(_, number)| *number != OPEN) {
                let part = part(&mut pieces[number as usize]);
                out[part.end] = member as u32;
                part.end += 1;
            }
            out
        }
    }

    /// The template without the lines, faces and curves of some of its `shells`.
    fn without(&self, shells: &Shells, gone: &[Shell]) -> Template {
        if gone.is_empty() {
            return self.clone();
        }
        let left = |count: usize, members: &[u32], part: fn(&Shell) -> Range<usize>| {
            let mut left = vec![true; count];
            for member in gone.iter().flat_map(|shell| &members[part(shell)]) {
                left[*member as usize] = false;
            }
            left
        };
        let lines = left(self.lines.len(), &shells.lines, |shell| shell.lines.clone());
        let faces = left(self.faces.len(), &shells.faces, |shell| shell.faces.clone());
        let curves = left(self.curves.len(), &shells.curves, |shell| shell.curves.clone());
        // The numbers the lines and curves that stay get, and the points still in use.
        let number = |left: &[bool]| -> Vec<u32> {
            let next = |next: &mut u32, left: &bool| {
                *next += u32::from(*left);
                Some(*next - u32::from(*left))
            };
            left.iter().scan(0, next).collect()
        };
        let (line_numbers, curve_numbers) = (number(&lines), number(&curves));
        let mut used = vec![false; self.points.len()];
        for (line, _) in self.lines.iter().zip(&lines).filter(|(_, left)| **left) {
            line.ends.iter().for_each(|end| used[*end as usize] = true);
        }
        let point_numbers = number(&used);
        let mut out = Template {
            points: self.points.iter().zip(&used).filter(|(_, used)| **used).map(|(p, _)| *p).collect(),
            ..Template::default()
        };
        for (line, _) in self.lines.iter().zip(&lines).filter(|(_, left)| **left) {
            out.lines.push(TemplateLine {
                ends: line.ends.map(|end| point_numbers[end as usize]),
                curve: line.curve.map(|curve| curve_numbers[curve as usize]),
                ..line.clone()
            });
        }
        for (curve, _) in self.curves.iter().zip(&curves).filter(|(_, left)| **left) {
            let lines = curve.lines.iter().map(|line| line_numbers[*line as usize]).collect();
            out.curves.push(TemplateCurve { lines, ..*curve });
        }
        for (face, _) in self.faces.iter().zip(&faces).filter(|(_, left)| **left) {
            let first = out.loops.len();
            for l in self.loops_of(face) {
                let start = out.corners.len();
                out.corners.extend(l.iter().map(|corner| point_numbers[*corner as usize]));
                out.loops.push(start..out.corners.len());
            }
            out.faces.push(TemplateFace { loops: first..out.loops.len(), ..face.clone() });
        }
        out
    }
}

/// The closed pieces of a template.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shells {
    pieces: Vec<Shell>,
    /// Indices into the template, those of one piece next to each other.
    lines: Vec<u32>,
    faces: Vec<u32>,
    curves: Vec<u32>,
}

impl Shells {
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.pieces.len()
    }
}

/// One closed piece: its parts of the lists in `Shells`.
#[derive(Clone, Debug, Default)]
struct Shell {
    lines: Range<usize>,
    faces: Range<usize>,
    curves: Range<usize>,
}

/// What a copy has added so far, by the template's indices.
#[derive(Default)]
struct Made {
    vertices: Vec<Option<VertexId>>,
    edges: Vec<EdgeId>,
    /// Scratch for the edges of one curve.
    members: Vec<EdgeId>,
}

/// All faces are looked through once this part of the vertices has moved.
const SCAN_SHARE: usize = 8;

impl Mesh {
    /// Applies `f` to vertex positions, stretching what is attached. A face that would
    /// stop being flat is automatically folded along new edges: it is
    /// split into triangles (worked out before the move, so they are valid) and the
    /// triangles that stay coplanar are merged back. Fails without changing anything if
    /// a face would collapse. Vertices that land on others weld.
    pub fn transform_vertices(
        &mut self,
        vertices: &BTreeSet<VertexId>,
        f: impl Fn(DVec3) -> DVec3,
    ) -> Result<(), MeshError> {
        self.transform_sorted(&SortedVertices::new(vertices.iter().copied().collect()), f)
    }

    fn transform_sorted(&mut self, vertices: &SortedVertices, f: impl Fn(DVec3) -> DVec3) -> Result<(), MeshError> {
        for id in vertices.iter() {
            let vertex = self.vertex(*id).ok_or(MeshError::Missing(id.0))?;
            if !f(vertex.pos).is_finite() {
                return Err(MeshError::Invalid("transform produced a non-finite point".into()));
            }
        }
        if self.move_clear_of_the_rest(vertices, &f) {
            return Ok(());
        }
        let mut m = self.clone();
        m.map_touched_curves(vertices, &f);
        for v in vertices.iter() {
            if let Some(vx) = m.vertices.get_mut(v) {
                vx.pos = f(vx.pos);
            }
        }
        let touched = self.view().faces_touching(self, vertices.iter());
        let mut diagonals: Vec<EdgeId> = Vec::new();
        let mut folded = Vec::new();
        for face in &touched {
            if m.face_is_flat(*face) {
                continue;
            }
            let tris = self.fold_triangles(*face);
            let old = m.faces.remove(face).expect("touched face exists");
            for t in tris {
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    if m.edge_between(a, b).is_none() {
                        diagonals.push(m.raw_edge(a, b));
                    }
                }
                folded.push(m.raw_face(Face {
                    hidden: old.hidden,
                    outer: Loop::from_slice(&t),
                    holes: Vec::new(),
                    material: old.material,
                    back_material: old.back_material,
                    uv: old.uv,
                }));
            }
        }
        m.close_flat_triangles(&folded);
        for e in diagonals {
            if m.edges.contains_key(&e) {
                m.merge_coplanar_at(e);
            }
        }
        for face in m.view().faces_touching(&m, vertices.iter()) {
            if !m.face_is_flat(face) {
                return Err(MeshError::WouldBend(face));
            }
        }
        let moved_edges: BTreeSet<_> = vertices.iter().flat_map(|v| m.edges_of_vertex(*v)).collect();
        // An edge with one end moving may close up and weld away; one moving whole may not.
        for id in &moved_edges {
            let (a, b) = m.edge_points(*id);
            if a.distance(b) < EPS && m.edges[id].v.iter().all(|end| vertices.contains(end)) {
                return Err(MeshError::ZeroLength);
            }
        }
        let moved_lines: Vec<_> = moved_edges.iter().map(|id| m.edge_points(*id)).collect();
        let moved: Vec<_> = vertices.iter().copied().filter(|v| m.vertices.contains_key(v)).collect();
        let points: Vec<_> = moved.iter().map(|v| m.pos(*v)).collect();
        let targets = m.locate(&points, |id| !vertices.contains(&id));
        let mut welded = false;
        for (v, target) in moved.iter().zip(targets) {
            if let Some(o) = target {
                m.weld(*v, o);
                welded = true;
            }
        }
        // Welding can leave two faces on the same loop (both halves of a fold); keep one.
        if welded {
            let mut seen = BTreeSet::new();
            let dupes: Vec<FaceId> =
                m.faces.iter().filter(|(_, f)| !seen.insert(canonical(&f.outer))).map(|(id, _)| *id).collect();
            for f in dupes {
                m.faces.remove(&f);
            }
        }
        m.split_moved_crossings(&moved_lines);
        m.prune_curves();
        *self = m;
        Ok(())
    }

    /// The triangles a face folds into, using every corner of its loops. A corner in the
    /// middle of a straight side gets a triangle without area, for it may be the one moving.
    fn fold_triangles(&self, face: FaceId) -> Vec<[VertexId; 3]> {
        let mut triangles = crate::triangulate_face(self, face);
        let used: BTreeSet<_> = triangles.iter().flatten().copied().collect();
        let corners: BTreeSet<_> = self.faces[&face].loops().flatten().copied().collect();
        for v in corners.difference(&used) {
            // Take the shortest side, which reaches no further than the corners next to `v`.
            let sides = triangles.iter().flat_map(|t| (0..3).map(|k| (t[k], t[(k + 1) % 3])));
            let around = sides.filter(|(a, b)| a != v && b != v && self.is_between(*v, *a, *b));
            let length = |(a, b): &(VertexId, VertexId)| self.pos(*a).distance(self.pos(*b));
            if let Some((a, b)) = around.min_by(|x, y| length(x).total_cmp(&length(y))) {
                triangles.push([a, *v, b]);
            }
        }
        triangles
    }

    /// Whether `v` lies on the segment `a..b`.
    fn is_between(&self, v: VertexId, a: VertexId, b: VertexId) -> bool {
        let p = self.pos(v);
        closest_on_segment(self.pos(a), self.pos(b), p).0.distance(p) < EPS
    }

    /// Removes the triangles whose corners ended up on one line. What lies across the long
    /// side takes the middle corner in instead, so no gap opens there.
    fn close_flat_triangles(&mut self, triangles: &[FaceId]) {
        let mut flat = Vec::new();
        for id in triangles {
            let [a, b, c] = self.faces[id].outer[..] else { continue };
            let side = |a, b| self.pos(a).distance(self.pos(b));
            let sides = [(side(a, b), a, b, c), (side(b, c), b, c, a), (side(c, a), c, a, b)];
            let (length, a, b, middle) = sides.into_iter().max_by(|x, y| x.0.total_cmp(&y.0)).expect("three sides");
            if self.is_between(middle, a, b) {
                flat.push((length, *id, a, b, middle));
            }
        }
        // Longest first: the triangle across a long side then still has three corners.
        flat.sort_by(|x, y| y.0.total_cmp(&x.0));
        for (_, id, a, b, middle) in flat {
            self.faces.remove(&id);
            if let Some(edge) = self.edge_between(a, b) {
                self.split_edge(edge, middle);
            }
        }
    }

    /// Moves `vertices` in place if that is all there is to it: nothing attaches them to
    /// the rest, their faces stay flat, and they land clear of everything else, so
    /// there is nothing to fold, weld or split. Returns whether it did.
    fn move_clear_of_the_rest(&mut self, vertices: &SortedVertices, f: &impl Fn(DVec3) -> DVec3) -> bool {
        // With every vertex moving there is no rest to attach to or land on.
        let whole = self.is_every_vertex(vertices);
        let mut moved_edges = Vec::new();
        if whole {
            moved_edges.extend(self.edges.keys().copied());
        } else {
            for v in vertices.iter() {
                for id in self.vertex_edges.get(v).into_iter().flatten() {
                    if !self.edges[id].v.iter().all(|end| vertices.contains(end)) {
                        return false;
                    }
                    moved_edges.push(*id);
                }
            }
            moved_edges.sort_unstable();
            moved_edges.dedup();
        }
        let touched = if whole {
            self.faces.keys().copied().collect()
        } else {
            self.view().faces_touching(self, vertices.iter())
        };
        let mapped = |v: &VertexId| self.vertices.get(v).map(|x| f(x.pos));
        let mut outer = Vec::new();
        for id in &touched {
            let face = &self.faces[id];
            if !whole && !face.loops().flatten().all(|v| vertices.contains(v)) {
                return false;
            }
            outer.clear();
            outer.extend(face.outer.iter().filter_map(mapped));
            if outer.len() != face.outer.len() {
                return false;
            }
            let Some(plane) = Plane::from_polygon(&outer) else { return false };
            let mut corners = outer.iter().copied().chain(face.holes.iter().flatten().filter_map(mapped));
            let flat = corners.all(|p| plane.distance(p).abs() <= EPS * 10.0);
            if !flat {
                return false;
            }
        }
        let mut boxes = Vec::with_capacity(if whole { 0 } else { moved_edges.len() });
        for id in &moved_edges {
            let [a, b] = self.edges[id].v;
            let (Some(a), Some(b)) = (mapped(&a), mapped(&b)) else { return false };
            if a.distance(b) < EPS {
                return false;
            }
            if !whole {
                boxes.push(Aabb::of([a, b]).expanded(EPS * 4.0));
            }
        }
        if !whole {
            let view = self.view();
            for area in boxes {
                let edges = view.edges_in(self, area);
                if edges.iter().any(|id| moved_edges.binary_search(id).is_err()) {
                    return false;
                }
                if view.faces_in(self, area).iter().any(|id| touched.binary_search(id).is_err()) {
                    return false;
                }
            }
        }
        self.map_touched_curves(vertices, f);
        for v in vertices.iter() {
            if let Some(vertex) = self.vertices.get_mut(v) {
                vertex.pos = f(vertex.pos);
            }
        }
        true
    }

    /// Sticky geometry also intersects edges which meet between their endpoints.
    /// Split in the candidate mesh so a failed transform never leaks partial edits.
    fn split_moved_crossings(&mut self, lines: &[(DVec3, DVec3)]) {
        let reach = |a: DVec3, b: DVec3| Aabb::of([a, b]).expanded(EPS * 2.0);
        let on = |p: DVec3, q: DVec3, x: DVec3| closest_on_segment(p, q, x).0.distance(x) < EPS;
        let view = self.view();
        let mut affected = BTreeSet::new();
        for (p, q) in lines {
            for id in view.edges_in(self, reach(*p, *q)) {
                let (a, b) = self.edge_points(id);
                if on(*p, *q, a) && on(*p, *q, b) {
                    affected.insert(id);
                }
            }
        }
        let mut crossings = Vec::new();
        for id in &affected {
            let (a, b) = self.edge_points(*id);
            for other in view.edges_in(self, reach(a, b)) {
                if other == *id || (affected.contains(&other) && other < *id) {
                    continue;
                }
                let (c, d) = self.edge_points(other);
                if parallel((b - a).normalize_or_zero(), (d - c).normalize_or_zero()) {
                    // Where edges overlap, each splits at the ends of the other.
                    let inside =
                        |p: DVec3, q: DVec3, x: DVec3| on(p, q, x) && x.distance(p) > EPS && x.distance(q) > EPS;
                    crossings.extend([c, d].into_iter().filter(|x| inside(a, b, *x)).map(|x| (*id, other, x)));
                    crossings.extend([a, b].into_iter().filter(|x| inside(c, d, *x)).map(|x| (*id, other, x)));
                } else if let Some((t, _)) = segment_intersection(a, b, c, d) {
                    let point = a + (b - a) * t;
                    let interior = (point.distance(a) > EPS && point.distance(b) > EPS)
                        || (point.distance(c) > EPS && point.distance(d) > EPS);
                    if interior {
                        crossings.push((*id, other, point));
                    }
                }
            }
        }
        crossings.sort_by_key(|(id, other, _)| (*id, *other));
        // A place met twice is split once: the second time its edges already end there.
        let points: Vec<_> = crossings.into_iter().map(|(_, _, point)| point).collect();
        let mut seeds = BTreeSet::new();
        if !points.is_empty() {
            let spots: Vec<_> = points.iter().map(|p| (*p, *p)).collect();
            let mut index = self.line_index(&spots);
            for point in points {
                let crossing: Vec<_> = self
                    .edges_near(&index, Aabb::at(point).expanded(crate::insert::MARGIN))
                    .into_iter()
                    .filter(|id| {
                        let (a, b) = self.edge_points(*id);
                        point.distance(a) > EPS
                            && point.distance(b) > EPS
                            && closest_on_segment(a, b, point).0.distance(point) < EPS
                    })
                    .collect();
                if crossing.is_empty() {
                    continue;
                }
                let vertex = self.add_vertex_in(&mut index, point);
                for edge in crossing {
                    let (a, b) = self.split_edge_indexed(&mut index, edge, vertex);
                    seeds.extend([a, b]);
                }
            }
        }
        if !seeds.is_empty() {
            seeds.extend(affected.into_iter().filter(|id| self.edges.contains_key(id)));
            self.rebuild_around(&seeds.into_iter().collect::<Vec<_>>(), None);
        }
    }

    /// Folds the faces changed since `before` that are no longer flat. Each step of an edit
    /// keeps to the tolerance, but over many edits a face can drift past it. The folds are
    /// too small to see, so their edges are soft.
    pub fn fold_bent_faces(&mut self, before: &Mesh) {
        let (mut faces, mut moved) = self.changed_since(before);
        moved.retain(|v| before.vertices.contains_key(v));
        faces.retain(|id| self.faces.contains_key(id));
        if moved.len() * SCAN_SHARE > self.vertices.len() {
            // Looking through all the faces costs less than indexing what moved.
            let has_moved = |v: &VertexId| before.vertices.get(v).is_some_and(|old| *old != self.vertices[v]);
            faces.extend(self.faces.iter().filter(|(_, f)| f.loops().flatten().any(has_moved)).map(|(id, _)| *id));
        } else if !moved.is_empty() {
            faces.extend(self.view().faces_touching(self, &moved));
        }
        faces.sort_unstable();
        faces.dedup();
        for id in faces {
            if self.face_is_flat(id) {
                continue;
            }
            let triangles = self.fold_triangles(id);
            let old = self.faces.remove(&id).expect("face exists");
            let mut seen = BTreeSet::new();
            let mut folded = Vec::new();
            for triangle in triangles {
                if !seen.insert(canonical(&triangle)) {
                    continue;
                }
                for k in 0..3 {
                    let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
                    if self.edge_between(a, b).is_none() {
                        let edge = self.raw_edge(a, b);
                        self.set_edge_flags(&[edge], Some(true), Some(true), None);
                    }
                }
                let part = Face { outer: Loop::from_slice(&triangle), holes: Vec::new(), ..old.clone() };
                // The first part keeps the id, so what refers to the face still finds it.
                if folded.is_empty() {
                    self.faces.insert(id, part);
                    folded.push(id);
                } else {
                    folded.push(self.raw_face(part));
                }
            }
            self.close_flat_triangles(&folded);
            for id in folded {
                if self.faces.contains_key(&id) && !self.face_is_flat(id) {
                    self.faces.remove(&id);
                }
            }
        }
    }

    /// Whether a face is flat and not degenerate.
    pub(crate) fn face_is_flat(&self, f: FaceId) -> bool {
        let face = &self.faces[&f];
        let Some(plane) = self.with_loop_points(&face.outer, Plane::from_polygon) else { return false };
        face.loops().flatten().all(|v| plane.distance(self.pos(*v)).abs() <= EPS * 10.0)
    }

    /// Deforms existing geometry without welding, retriangulating or changing IDs.
    /// Rejects collapsed/non-planar faces atomically; intended for triangulated terrain.
    pub fn deform_vertices(
        &mut self,
        vertices: &BTreeSet<VertexId>,
        f: impl Fn(DVec3) -> DVec3,
    ) -> Result<(), MeshError> {
        if vertices.iter().any(|id| !self.vertices.contains_key(id)) {
            return Err(MeshError::Invalid("deformation vertex is missing".into()));
        }
        let mut candidate = self.clone();
        candidate.map_touched_curves(&SortedVertices::new(vertices.iter().copied().collect()), &f);
        for id in vertices {
            let vertex = candidate.vertices.get_mut(id).unwrap();
            vertex.pos = f(vertex.pos);
            if !vertex.pos.is_finite() {
                return Err(MeshError::Invalid("deformation produced a non-finite point".into()));
            }
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }

    pub fn move_vertices(&mut self, vertices: &BTreeSet<VertexId>, offset: DVec3) -> Result<(), MeshError> {
        self.transform_vertices(vertices, |p| p + offset)
    }

    /// Moves elements: the vertices they touch.
    pub fn move_elements(&mut self, elements: &[Element], offset: DVec3) -> Result<(), MeshError> {
        self.transform_elements(elements, |p| p + offset)
    }

    /// Applies `f` to the vertices of elements (Rotate, Scale).
    pub fn transform_elements(&mut self, elements: &[Element], f: impl Fn(DVec3) -> DVec3) -> Result<(), MeshError> {
        self.transform_sorted(&self.sorted_vertices_of(elements), f)
    }

    /// Copies elements `copies` times, each `offset` further on, as Move with Ctrl does
    /// (and "5x" in the VCB). The copies stick to whatever they touch.
    pub fn copy_elements(
        &mut self,
        elements: &[Element],
        offset: DVec3,
        copies: usize,
    ) -> Result<Vec<Element>, MeshError> {
        if offset.length() < EPS {
            return Err(MeshError::ZeroLength);
        }
        self.copy_elements_with(elements, copies, |p, k| p + offset * k as f64)
    }

    /// Copies elements `copies` times, the k-th copy mapped by `f(p, k)`.
    pub fn copy_elements_with(
        &mut self,
        elements: &[Element],
        copies: usize,
        f: impl Fn(DVec3, usize) -> DVec3,
    ) -> Result<Vec<Element>, MeshError> {
        let t = Template::of(self, elements);
        let shells = t.shells();
        let mut out = Vec::with_capacity((t.lines.len() + t.faces.len()) * copies.max(1));
        let (mut placed, mut made) = (Vec::new(), Made::default());
        for k in 1..=copies.max(1) {
            let map = |p| f(p, k);
            if !t.placed(map, &mut placed) {
                return Err(MeshError::Invalid("copy produced a non-finite point".into()));
            }
            let clear = self.clear_shells(&t, &shells, &placed);
            made.vertices.clear();
            made.vertices.resize(t.points.len(), None);
            made.edges.resize(t.lines.len(), EdgeId(0));
            for shell in &clear {
                self.place_shell(&t, &shells, shell, &placed, &map, &mut made, &mut out)?;
            }
            if clear.len() == shells.pieces.len() && t.lines.len() == shells.lines.len() {
                continue;
            }
            out.extend(self.stamp(&t.without(&shells, &clear), map)?);
        }
        self.prune_curves();
        Ok(out)
    }

    /// The shells that keep their shape at `placed` and land clear of the mesh and of
    /// each other, so nothing can cross or join them. Those need no intersecting and no
    /// face finding.
    fn clear_shells(&self, t: &Template, shells: &Shells, placed: &[DVec3]) -> Vec<Shell> {
        let at = |i: &u32| placed[*i as usize];
        let ends = |i: &u32| t.lines[*i as usize].ends.map(|end| placed[end as usize]);
        let mut outline = Vec::new();
        let mut flat = |face: &TemplateFace| {
            outline.clear();
            outline.extend(t.outer(face).iter().map(at));
            Plane::from_polygon(&outline)
                .is_some_and(|plane| t.loops_of(face).flatten().all(|i| plane.distance(at(i)).abs() <= EPS * 10.0))
        };
        let mut usable = |shell: &Shell| {
            let long = |i: &u32| {
                let [a, b] = ends(i);
                a.distance(b) >= EPS
            };
            shells.lines[shell.lines.clone()].iter().all(long)
                && shells.faces[shell.faces.clone()].iter().all(|i| flat(&t.faces[*i as usize]))
        };
        let area =
            |shell: &Shell| Aabb::of(shells.lines[shell.lines.clone()].iter().flat_map(ends)).expanded(EPS * 4.0);
        let candidates: Vec<_> =
            shells.pieces.iter().filter(|shell| usable(shell)).map(|shell| (area(shell), shell)).collect();
        if candidates.is_empty() {
            return Vec::new();
        }
        let tree = Bvh::new(candidates.iter().enumerate().map(|(i, (area, _))| (*area, i)).collect());
        let view = self.view();
        let clear = |(i, (reach, _)): &(usize, &(Aabb, &Shell))| {
            !tree.any(*reach, |other| other != i)
                && view.edges_in(self, *reach).is_empty()
                && view.faces_in(self, *reach).is_empty()
        };
        candidates.iter().enumerate().filter(clear).map(|(_, (_, shell))| (*shell).clone()).collect()
    }

    /// Adds a shell as it is, moved to `placed` by `f`. See `clear_shells` for when that
    /// is right.
    #[expect(clippy::too_many_arguments)]
    fn place_shell(
        &mut self,
        t: &Template,
        shells: &Shells,
        shell: &Shell,
        placed: &[DVec3],
        f: &impl Fn(DVec3) -> DVec3,
        made: &mut Made,
        out: &mut Vec<Element>,
    ) -> Result<(), MeshError> {
        for index in &shells.lines[shell.lines.clone()] {
            let line = &t.lines[*index as usize];
            let v = line.ends.map(|end| {
                let end = end as usize;
                *made.vertices[end].get_or_insert_with(|| self.raw_vertex(placed[end]))
            });
            let id = EdgeId(self.reserve_id());
            let mut edge = Edge::new(v[0], v[1]);
            let appearance = &line.appearance;
            edge.soft = appearance.soft;
            edge.smooth = appearance.smooth;
            edge.hidden = appearance.hidden;
            edge.material = appearance.material;
            self.link_edge(id, edge);
            made.edges[*index as usize] = id;
            out.push(Element::Edge(id));
        }
        for curve in shells.curves[shell.curves.clone()].iter().map(|i| &t.curves[*i as usize]) {
            made.members.clear();
            made.members.extend(curve.lines.iter().map(|line| made.edges[*line as usize]));
            self.register_curve_unpruned(&made.members, curve.curve.mapped(f))?;
        }
        for face in shells.faces[shell.faces.clone()].iter().map(|i| &t.faces[*i as usize]) {
            let corner = |i: &u32| made.vertices[*i as usize].expect("a face brings its edges");
            let mut loops = t.loops_of(face).map(|l| l.iter().map(corner).collect::<Loop>());
            let outer = loops.next().expect("a face has an outer loop");
            let id = self.raw_face(Face {
                hidden: face.hidden,
                outer,
                holes: loops.collect(),
                material: face.material,
                back_material: face.back_material,
                uv: face.uv,
            });
            let wanted = t.facing(face, f);
            if self.face_normal(id).is_some_and(|n| n.dot(wanted) < 0.0) {
                self.faces.get_mut(&id).ok_or(MeshError::Missing(id.0))?.reverse();
            }
            out.push(Element::Face(id));
        }
        Ok(())
    }

    /// Draws a template's lines mapped by `f`, then gives the faces that formed the
    /// template's facing, materials and edge flags. Returns the new elements.
    pub fn stamp(&mut self, t: &Template, f: impl Fn(DVec3) -> DVec3) -> Result<Vec<Element>, MeshError> {
        let mut out = Vec::new();
        let mut placed = Vec::new();
        if !t.placed(&f, &mut placed) {
            return Err(MeshError::Invalid("stamp produced a non-finite point".into()));
        }
        let at = |i: &u32| placed[*i as usize];
        let ends = |line: &TemplateLine| line.ends.map(|end| placed[end as usize]);
        let mut lines: Vec<(DVec3, DVec3)> = t.lines.iter().map(ends).map(|[a, b]| (a, b)).collect();
        lines.retain(|(a, b)| a.distance(*b) >= EPS);
        if lines.is_empty() {
            return Ok(out);
        }
        let has_holes =
            t.faces.iter().any(|face| face.loops.len() > 1) || self.faces.values().any(|face| !face.holes.is_empty());
        let existing = has_holes.then(|| self.clone());
        let before: BTreeSet<_> = self.faces.keys().copied().collect();
        let edges = self.add_lines(&lines, None)?;
        out.extend(edges.into_iter().map(Element::Edge));
        let styled: Vec<_> = t
            .lines
            .iter()
            .filter(|line| {
                let appearance = &line.appearance;
                appearance.soft || appearance.smooth || appearance.hidden || appearance.material.is_some()
            })
            .collect();
        let ends: Vec<_> = styled.iter().flat_map(|line| ends(line)).collect();
        let found = self.locate(&ends, |_| true);
        for (line, ends) in styled.into_iter().zip(found.as_chunks::<2>().0) {
            let appearance = &line.appearance;
            if let [Some(x), Some(y)] = *ends
                && let Some(e) = self.edge_between(x, y)
            {
                let edge = self.edges.get_mut(&e).ok_or(MeshError::Missing(e.0))?;
                edge.soft = appearance.soft;
                edge.smooth = appearance.smooth;
                edge.hidden = appearance.hidden;
                edge.material = appearance.material;
            }
        }
        if !t.curves.is_empty() {
            for (template, members) in t.curves.iter().zip(self.stamped_curves(t, &placed)) {
                if !members.is_empty() {
                    self.register_curve_unpruned(&members, template.curve.mapped(&f))?;
                }
            }
        }
        self.prune_curves();
        if has_holes {
            let mut regions = t
                .faces
                .iter()
                .filter_map(|face| {
                    let mapped = t.outer(face).iter().map(at).collect::<Vec<_>>();
                    let plane = Plane::from_polygon(&mapped)?;
                    let (u, v) = plane.basis();
                    let project = |p: DVec3| rysmo_math::DVec2::new(p.dot(u), p.dot(v));
                    Some((
                        plane,
                        mapped.into_iter().map(project).collect::<Vec<_>>(),
                        t.holes(face).map(|h| h.iter().map(|i| project(at(i))).collect::<Vec<_>>()).collect::<Vec<_>>(),
                    ))
                })
                .collect::<Vec<_>>();
            if let Some(existing) = &existing {
                for (id, face) in existing.faces().filter(|(_, face)| !face.holes.is_empty()) {
                    let Some(plane) = existing.face_plane(id) else { continue };
                    let (u, v) = plane.basis();
                    let project = |p: DVec3| rysmo_math::DVec2::new(p.dot(u), p.dot(v));
                    regions.push((
                        plane,
                        face.outer.iter().map(|v| project(existing.pos(*v))).collect(),
                        face.holes
                            .iter()
                            .map(|hole| hole.iter().map(|v| project(existing.pos(*v))).collect())
                            .collect(),
                    ));
                }
            }
            let existing = existing.as_ref().map(|mesh| (mesh, mesh.view()));
            let remove = self
                .faces
                .iter()
                .filter(|(id, _)| !before.contains(id))
                .filter_map(|(id, face)| {
                    let plane = self.face_plane(*id)?;
                    let centre = self.loop_points(&face.outer).iter().copied().sum::<DVec3>() / face.outer.len() as f64;
                    let point = if self.face_contains(*id, centre) {
                        centre
                    } else {
                        face.outer.iter().zip(face.outer.iter().cycle().skip(1)).find_map(|(a, b)| {
                            let a = self.pos(*a);
                            let b = self.pos(*b);
                            let p = (a + b) * 0.5 + plane.normal.cross(b - a).normalize() * EPS * 10.;
                            self.face_contains(*id, p).then_some(p)
                        })?
                    };
                    let mut in_hole = false;
                    let mut covered = existing.as_ref().is_some_and(|(mesh, view)| {
                        let near = view.faces_in(mesh, Aabb::at(point).expanded(EPS * 2.0));
                        near.into_iter().any(|id| mesh.face_contains(id, point))
                    });
                    for (plane, outer, holes) in &regions {
                        if plane.distance(point).abs() > EPS {
                            continue;
                        }
                        let (u, v) = plane.basis();
                        let p = rysmo_math::DVec2::new(point.dot(u), point.dot(v));
                        let hole = holes
                            .iter()
                            .any(|h| rysmo_math::point_in_polygon_2d(p, h, EPS) == rysmo_math::PolygonSide::Inside);
                        in_hole |= hole;
                        covered |=
                            rysmo_math::point_in_polygon_2d(p, outer, EPS) == rysmo_math::PolygonSide::Inside && !hole;
                    }
                    (in_hole && !covered).then_some(*id)
                })
                .collect::<Vec<_>>();
            for face in remove {
                self.faces.remove(&face);
            }
        }
        let mapped: Vec<Vec<DVec3>> = t.faces.iter().map(|face| t.outer(face).iter().map(at).collect()).collect();
        let found = self.locate(&mapped.concat(), |_| true);
        let mut found = found.as_slice();
        let view = self.view();
        for (face, mapped) in t.faces.iter().zip(&mapped) {
            let (corners, rest) = found.split_at(mapped.len());
            found = rest;
            let ids: Option<Vec<VertexId>> = corners.iter().copied().collect();
            let Some(ids) = ids else { continue };
            let want = canonical(&ids);
            // A face that holds the outline holds its first corner.
            let found = view.faces_at(self, ids[0]).into_iter().find(|id| {
                let g = &self.faces[id];
                let c = canonical(&g.outer);
                c == want || (c.len() >= want.len() && want.iter().all(|v| g.outer.contains(v)))
            });
            let Some(id) = found else { continue };
            let wanted = t.facing(face, &f);
            if self.face_normal(id).is_some_and(|n| n.dot(wanted) < 0.0) {
                self.faces.get_mut(&id).ok_or(MeshError::Missing(id.0))?.reverse();
            }
            let g = self.faces.get_mut(&id).ok_or(MeshError::Missing(id.0))?;
            g.material = face.material;
            g.back_material = face.back_material;
            g.hidden = face.hidden;
            g.uv = face.uv;
            out.push(Element::Face(id));
        }
        Ok(out)
    }

    /// For each template curve, the edges along its lines at `placed`.
    fn stamped_curves(&self, t: &Template, placed: &[DVec3]) -> Vec<Vec<EdgeId>> {
        let view = self.view();
        let along = |template: &TemplateCurve| {
            let mut members = BTreeSet::new();
            for line in &template.lines {
                let [a, b] = t.lines[*line as usize].ends.map(|end| placed[end as usize]);
                for id in view.edges_in(self, Aabb::of([a, b]).expanded(EPS * 4.0)) {
                    let (p, q) = self.edge_points(id);
                    if on_segment(p, a, b) && on_segment(q, a, b) {
                        members.insert(id);
                    }
                }
            }
            members.into_iter().collect()
        };
        t.curves.iter().map(along).collect()
    }

    /// Takes elements out of the mesh into a new mesh, with fresh ids from this mesh's
    /// counter (the caller syncs the document counter). Edges still used by faces that
    /// stay are copied rather than moved. Faces bring their edges.
    pub fn extract(&mut self, elements: &[Element]) -> Mesh {
        let mut faces: BTreeSet<FaceId> = BTreeSet::new();
        let mut edges: BTreeSet<EdgeId> = BTreeSet::new();
        for e in elements {
            match e {
                Element::Face(f) if self.faces.contains_key(f) => {
                    faces.insert(*f);
                    edges.extend(self.face_edges(*f));
                }
                Element::Edge(id) if self.edges.contains_key(id) => {
                    edges.insert(*id);
                }
                _ => {}
            }
        }
        let mut out = Mesh::new();
        out.next_id = self.next_id;
        let mut map: BTreeMap<VertexId, VertexId> = BTreeMap::new();
        let mut vmap =
            |out: &mut Mesh, m: &Mesh, v: VertexId| *map.entry(v).or_insert_with(|| out.raw_vertex(m.pos(v)));
        let mut curve_map = BTreeMap::new();
        let curve_members = self.curve_members();
        for e in &edges {
            let [a, b] = self.edges[e].v;
            let (x, y) = (vmap(&mut out, self, a), vmap(&mut out, self, b));
            let n = out.raw_edge(x, y);
            out.edges.get_mut(&n).expect("just made").set_flags(self.edges[e].flags());
            if let Some(curve) = self.edges[e].curve {
                let mapped = *curve_map.entry(curve).or_insert_with(|| {
                    let id = crate::CurveId(out.reserve_id());
                    let mut descriptor = self.curves[&curve];
                    if curve_members[&curve].iter().any(|id| !edges.contains(id)) {
                        descriptor.kind = crate::CurveKind::Polyline;
                    }
                    out.curves.insert(id, descriptor);
                    id
                });
                out.edges.get_mut(&n).unwrap().curve = Some(mapped);
            }
        }
        for f in &faces {
            let face = &self.faces[f];
            let mapped = Face {
                hidden: face.hidden,
                outer: face.outer.iter().map(|v| vmap(&mut out, self, *v)).collect(),
                holes: face.holes.iter().map(|h| h.iter().map(|v| vmap(&mut out, self, *v)).collect()).collect(),
                material: face.material,
                back_material: face.back_material,
                uv: face.uv,
            };
            out.raw_face(mapped);
        }
        for f in &faces {
            self.faces.remove(f);
        }
        let used: BTreeSet<_> =
            self.faces.values().flat_map(|f| f.loop_edges()).map(|(a, b)| crate::mesh::key(a, b)).collect();
        let mut broken = BTreeSet::new();
        for e in &edges {
            let [a, b] = self.edges[e].v;
            if !used.contains(&crate::mesh::key(a, b)) {
                if let Some(curve) = self.edges[e].curve {
                    broken.insert(curve);
                }
                self.remove_edge_raw(*e);
            }
        }
        // What is left of a circle or arc is no longer one.
        for id in broken {
            if let Some(curve) = self.curves.get_mut(&id) {
                curve.kind = crate::CurveKind::Polyline;
            }
        }
        self.remove_orphan_vertices();
        self.prune_curves();
        self.next_id = out.next_id;
        out
    }

    /// Applies `f` to every vertex (moving a whole definition's geometry, for example
    /// to put its origin somewhere else). No folding: `f` should be affine.
    pub fn map_all(&mut self, f: impl Fn(DVec3) -> DVec3) {
        for curve in self.curves.values_mut() {
            *curve = curve.mapped(&f);
        }
        for v in self.vertices.values_mut() {
            v.pos = f(v.pos);
        }
    }
}

#[cfg(test)]
mod template_tests {
    use super::*;
    use crate::{Curve, CurveKind, TexturePlacement};

    #[test]
    fn mirrored_template_preserves_holes_materials_uv_curves_and_visibility() {
        let mut source = Mesh::new();
        for ring in [
            [DVec3::ZERO, DVec3::X * 4., DVec3::new(4., 4., 0.), DVec3::Y * 4.],
            [DVec3::new(1., 1., 0.), DVec3::new(3., 1., 0.), DVec3::new(3., 3., 0.), DVec3::new(1., 3., 0.)],
        ] {
            let lines: Vec<_> = ring.iter().zip(ring.iter().cycle().skip(1)).take(4).map(|(a, b)| (*a, *b)).collect();
            source.add_lines(&lines, Some(DVec3::Z)).unwrap();
        }
        let inner = source.faces().find(|(id, _)| (source.face_area(*id) - 4.).abs() < EPS).unwrap().0;
        source.erase(&[Element::Face(inner)]);
        let face = source.faces().next().unwrap().0;
        let placement = TexturePlacement { offset: [0.2, 0.4], scale: [2., 3.], rotation: 0.3, ..Default::default() };
        let polygon = source.faces.get_mut(&face).unwrap();
        polygon.material = Some(MaterialId(41));
        polygon.back_material = Some(MaterialId(42));
        polygon.uv = Some(placement);
        polygon.hidden = true;
        for edge in source.edges.values_mut() {
            edge.soft = true;
            edge.smooth = true;
            edge.hidden = true;
            edge.material = Some(MaterialId(43));
        }
        let polygon = source.face(face).unwrap();
        let curve_edges = polygon
            .outer
            .iter()
            .zip(polygon.outer.iter().cycle().skip(1))
            .take(4)
            .map(|(a, b)| source.edge_between(*a, *b).unwrap())
            .collect::<Vec<_>>();
        source
            .register_curve(
                &curve_edges,
                Curve {
                    kind: CurveKind::Polyline,
                    faceted: false,
                    centre: DVec3::ZERO,
                    normal: DVec3::Z,
                    start: DVec3::X,
                    radius: 0.,
                    segments: 4,
                    sweep: 0.,
                },
            )
            .unwrap();
        let expected_normal = source.face_normal(face).unwrap();
        let template = Template::whole(&source);
        let mut target = Mesh::new();
        target.stamp(&template, |p| DVec3::new(10. - p.x, 2. + p.y, 3. + p.z)).unwrap();
        target.validate().unwrap();
        assert_eq!(target.face_count(), 1);
        let (id, polygon) = target.faces().next().unwrap();
        assert_eq!(polygon.holes.len(), 1);
        assert!((target.face_area(id) - 12.).abs() < EPS);
        let normal = target.face_normal(id).unwrap();
        assert!(normal.dot(expected_normal) > 0.99, "source {expected_normal:?}, target {normal:?}");
        assert_eq!(polygon.material, Some(MaterialId(41)));
        assert_eq!(polygon.back_material, Some(MaterialId(42)));
        assert_eq!(polygon.uv, Some(placement));
        assert!(polygon.hidden);
        assert!(target.edges().all(|(_, e)| e.soft && e.smooth && e.hidden && e.material == Some(MaterialId(43))));
        let (curve, value) = target.curves().next().unwrap();
        assert_eq!(target.curves().count(), 1);
        assert_eq!(value.kind, CurveKind::Polyline);
        assert_eq!(target.curve_edges(curve).len(), 4);
    }
}
