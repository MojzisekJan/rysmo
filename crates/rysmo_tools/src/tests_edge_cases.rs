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
