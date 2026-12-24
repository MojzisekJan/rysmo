//! Unusual values, and models that change while an operation is under way.

use rysmo_mesh::Element;
use rysmo_model::{Command, Editor};

use crate::tests::{Rig, v};
use crate::*;

fn boxed(tool: ToolKind) -> Rig {
    let mut r = Rig::new(ToolKind::PushPull);
    r.rectangle(v(0.0, 0.0, 0.0), v(2.0, 1.0, 0.0));
    r.click(v(1.0, 0.5, 0.0));
    r.hover(v(1.0, 0.5, 0.5));
    r.type_vcb("1000").unwrap();
    r.tools.set_tool(tool);
    r.editor.clear_selection();
    r
}

fn size(editor: &Editor) -> rysmo_math::DVec3 {
    let (lo, hi) = editor.mesh().bounds().unwrap();
    hi - lo
}

#[test]
fn huge_lengths_and_side_counts_are_refused_before_drawing() {
    for text in ["1e300m", "1e12m", "-1e12m"] {
        let mut r = Rig::new(ToolKind::Line);
        r.click(v(0.0, 0.0, 0.0));
        r.hover(v(1.0, 0.0, 0.0));
        assert!(r.type_vcb(text).is_err(), "{text}");
        assert!(r.tools.busy(), "{text}");
        assert_eq!(r.editor.undo_depth(), 0, "{text}");
    }
    for tool in [ToolKind::Circle, ToolKind::Polygon, ToolKind::Arc] {
        for text in ["4294967295s", "4097s", "1000000", "1e30"] {
            let mut r = Rig::new(tool);
            let before = (r.tools.circle_segments(), r.tools.polygon_segments(), r.tools.arc_segments());
            assert!(r.type_vcb(text).is_err(), "{tool:?} {text}");
            assert_eq!((r.tools.circle_segments(), r.tools.polygon_segments(), r.tools.arc_segments()), before);
        }
    }
}

#[test]
fn a_plain_side_count_is_exact_in_every_unit() {
    use rysmo_model::Units::*;
    for units in [Millimetres, Metres, Centimetres, Inches, Feet, Architectural, Fractional] {
        let mut r = Rig::new(ToolKind::Circle);
        if r.editor.doc().units != units {
            r.editor.apply(Command::SetUnits { units }).unwrap();
        }
        for sides in 3..=4096u32 {
            assert_eq!(r.type_vcb(&sides.to_string()), Ok(()), "{units:?} {sides}");
            assert_eq!(r.tools.circle_segments(), sides, "{units:?}");
        }
    }
}

#[test]
fn an_arc_chord_of_zero_is_refused_and_keeps_the_operation() {
    let mut r = Rig::new(ToolKind::Arc);
    r.click(v(0.0, 0.0, 0.0));
    r.hover(v(1.0, 0.0, 0.0));
    assert!(r.type_vcb("0").is_err());
    r.type_vcb("1m").unwrap();
    r.hover(v(0.5, 0.3, 0.0));
    r.type_vcb("250").unwrap();
    assert_eq!(r.editor.mesh().edge_count(), 12);
}

#[test]
fn a_decimal_comma_scales_one_axis() {
    for text in ["1,5", "1.5", "3m", "3,0m", "9' 10 1/9\""] {
        let mut r = boxed(ToolKind::Scale);
        r.editor.select_all();
        r.click(v(2.0, 0.5, 0.5));
        assert_eq!(r.tools.vcb_label(), "Red Scale");
        r.type_vcb(text).unwrap();
        let s = size(&r.editor);
        assert!((s.x - 3.0).abs() < 1e-3, "{text}: {s}");
        assert!((s.y - 1.0).abs() < 1e-9 && (s.z - 1.0).abs() < 1e-9, "{text}: {s}");
    }
}

#[test]
fn a_rotation_refuses_values_that_are_not_angles_and_keeps_going() {
    let mut r = boxed(ToolKind::Rotate);
    r.editor.select_all();
    r.click(v(0.0, 0.0, 0.0));
    r.click(v(2.0, 0.0, 0.0));
    r.hover(v(1.0, 1.0, 0.0));
    let before = r.editor.doc().clone();
    for text in ["NaN", "inf", "1e400"] {
        assert!(r.type_vcb(text).is_err(), "{text}");
        assert!(r.tools.busy(), "{text}");
        assert_eq!(r.editor.doc(), &before);
    }
}

#[test]
fn a_new_angle_keeps_a_divided_rotation_divided() {
    let mut r = Rig::new(ToolKind::Rotate);
    let line = r.editor.apply(Command::DrawLines { lines: vec![[v(1.0, 0.0, 0.0), v(2.0, 0.0, 0.0)]], facing: None });
    r.editor.set_selection(line.unwrap().created);
    r.click(v(0.0, 0.0, 0.0));
    r.click(v(1.5, 0.0, 0.0));
    r.hover(v(0.0, 1.5, 0.0));
    r.mods.ctrl = true;
    r.type_vcb("90").unwrap();
    r.type_vcb("/3").unwrap();
    assert!(r.editor.mesh().find_vertex(v(0.0, 2.0, 0.0)).is_some());
    r.type_vcb("180").unwrap();
    assert_eq!(r.editor.mesh().edge_count(), 4);
    assert!(r.editor.mesh().find_vertex(v(-2.0, 0.0, 0.0)).is_some());
    assert!(r.editor.mesh().find_vertex(v(1.0, 3f64.sqrt(), 0.0)).is_some());
}

#[test]
fn shift_after_an_arrow_key_holds_that_axis() {
    let start = v(0.6, 0.3, 1.0);
    // On the red line through the start, and beside it.
    for snapped in [v(2.0, 1.0, 1.0), v(2.0, 0.0, 1.0)] {
        let mut r = boxed(ToolKind::Line);
        r.click(start);
        r.key(Key::Right);
        r.hover(snapped);
        r.mods.shift = true;
        let ctx = Ctx { view: &r.view, cursor: r.view.project(snapped).unwrap(), modifiers: r.mods, scale: 1.0 };
        r.tools.key(&mut r.editor, &ctx, Key::Shift(true));
        r.hover(v(1.5, 0.9, 1.0));
        let p = r.tools.preview(&r.editor).inference.unwrap().point;
        assert!((p.y - start.y).abs() < 1e-9 && (p.z - start.z).abs() < 1e-9, "{p}");
    }
}

#[test]
fn a_freehand_curve_dragged_over_the_horizon_does_not_jump() {
    let mut r = Rig::new(ToolKind::Freehand);
    r.hover(v(0.5, 0.5, 0.0));
    r.ev(v(0.5, 0.5, 0.0), Pointer::Down { clicks: 1 });
    r.hover(v(1.0, 1.0, 0.0));
    r.hover(v(1.5, 1.8, 0.0));
    let sky = Ctx { view: &r.view, cursor: rysmo_math::DVec2::new(500.0, -2000.0), modifiers: r.mods, scale: 1.0 };
    r.tools.pointer(&mut r.editor, &sky, Pointer::Move);
    r.tools.pointer(&mut r.editor, &sky, Pointer::Up);
    let s = size(&r.editor);
    assert!(s.x < 1.01 && s.y < 1.31, "{s}");
}

#[test]
fn an_outside_change_ends_operations_on_elements_it_may_have_replaced() {
    for tool in [ToolKind::Move, ToolKind::PushPull, ToolKind::Offset, ToolKind::Rotate] {
        let mut r = boxed(tool);
        r.click(v(0.6, 0.3, 1.0));
        r.hover(v(1.4, 0.7, 1.0));
        assert!(r.tools.busy(), "{tool:?}");
        r.editor.undo();
        r.editor.apply(Command::DrawLines { lines: vec![[v(5.0, 5.0, 0.0), v(6.0, 5.0, 0.0)]], facing: None }).unwrap();
        let before = r.editor.doc().clone();
        r.click(v(1.4, 0.7, 1.0));
        assert_eq!(r.editor.doc(), &before, "{tool:?}");
        let mut r = boxed(tool);
        r.click(v(0.6, 0.3, 1.0));
        r.hover(v(1.4, 0.7, 1.0));
        r.editor.undo();
        assert!(r.type_vcb("500").is_err(), "{tool:?}");
        assert!(!r.tools.busy(), "{tool:?}");
    }
}

#[test]
fn a_changed_context_ends_the_operation_and_forgets_resting_points() {
    let mut r = boxed(ToolKind::Line);
    r.editor.select_all();
    let elements = r.editor.selected();
    let group = r.editor.apply(Command::MakeGroup { elements }).unwrap().created[0];
    let Element::Instance(id) = group else { panic!("expected a group") };
    r.editor.apply(Command::Move { elements: vec![group], offset: v(1.0, 0.0, 0.0) }).unwrap();
    r.click(v(1.0, 0.0, 0.0));
    r.hover(v(4.0, 1.5, 0.0));
    assert!(r.tools.busy());
    r.editor.enter(id).unwrap();
    let before = r.editor.doc().clone();
    r.click(v(3.5, 2.0, 0.0));
    assert_eq!(r.editor.doc(), &before);
    assert!(r.tools.hints.is_empty() || r.tools.hints.iter().all(|h| r.editor.mesh().find_vertex(*h).is_some()));
}

#[test]
fn a_triple_click_reaches_the_whole_of_a_long_chain_quickly() {
    let mut r = Rig::new(ToolKind::Select);
    let n = 3000;
    // Drawn from the far end, so ids run against the walk from the first point.
    let lines = (0..n)
        .rev()
        .map(|i| [v(i as f64, (i % 2) as f64, 0.0), v(i as f64 + 1.0, ((i + 1) % 2) as f64, 0.0)])
        .collect();
    r.editor.apply(Command::DrawLines { lines, facing: None }).unwrap();
    let first = r.editor.mesh().edges().last().unwrap().0;
    let last = r.editor.mesh().edges().next().unwrap().0;
    let start = std::time::Instant::now();
    for edge in [first, last] {
        assert_eq!(crate::tools::connected(r.editor.mesh(), Element::Edge(edge)).len(), n);
    }
    assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
}

#[test]
fn softening_a_group_with_the_eraser_adds_no_undo_step() {
    let mut r = boxed(ToolKind::Eraser);
    r.editor.select_all();
    let elements = r.editor.selected();
    r.editor.apply(Command::MakeGroup { elements }).unwrap();
    let depth = r.editor.undo_depth();
    r.mods.ctrl = true;
    r.click(v(1.0, 0.5, 1.0));
    assert_eq!(r.editor.undo_depth(), depth);
    r.mods.ctrl = false;
    r.click(v(1.0, 0.5, 1.0));
    assert_eq!(r.editor.undo_depth(), depth + 1);
}

#[test]
fn changing_the_style_does_not_end_an_operation() {
    let mut r = boxed(ToolKind::Move);
    r.click(v(0.6, 0.3, 1.0));
    r.hover(v(1.4, 0.7, 1.0));
    let mut style = r.editor.doc().style;
    style.xray_opacity = 0.25;
    r.editor.apply(Command::SetStyle { style }).unwrap();
    r.hover(v(1.5, 0.7, 1.0));
    assert!(r.tools.busy());
}
