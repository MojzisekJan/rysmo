use super::*;

fn frame(ctx: &egui::Context, app: &mut App3d, events: Vec<egui::Event>) -> egui::FullOutput {
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280., 1000.))),
            events,
            ..Default::default()
        },
        |ui| panel(ui.ctx(), app),
    );
    output.textures_delta.clear();
    output
}
fn text_rect(shape: &egui::Shape, label: &str) -> Option<egui::Rect> {
    match shape {
        egui::Shape::Text(text) if text.galley.job.text == label => {
            Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
        }
        egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| text_rect(shape, label)),
        _ => None,
    }
}
fn click(ctx: &egui::Context, app: &mut App3d, label: &str) {
    frame(ctx, app, vec![]);
    let mut output = frame(ctx, app, vec![]);
    let mut target = None;
    for _ in 0..12 {
        let (rect, clip) = output
            .shapes
            .iter()
            .find_map(|shape| text_rect(&shape.shape, label).map(|rect| (rect, shape.clip_rect)))
            .unwrap_or_else(|| panic!("Missing control: {label}"));
        let pos = rect.center();
        if clip.contains(pos) {
            target = Some(pos);
            break;
        }
        frame(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(clip.center()),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    delta: egui::vec2(0., if pos.y < clip.top() { 100. } else { -100. }),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        for _ in 0..4 {
            output = frame(ctx, app, vec![]);
        }
    }
    let pos = target.unwrap_or_else(|| panic!("Cannot scroll control into view: {label}"));
    frame(
        ctx,
        app,
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
    );
    frame(
        ctx,
        app,
        vec![egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
}
fn fixture() -> (egui::Context, App3d, rysmo_model::InstanceId, DefinitionId) {
    let mut editor = rysmo_model::Editor::with_document(Spec::default().document().unwrap());
    let instance = *editor.doc().root.instances.keys().next().unwrap();
    let definition = editor.doc().root.instances[&instance].definition;
    editor
        .apply(Command::Copy {
            elements: vec![Element::Instance(instance)],
            offset: rysmo_math::DVec3::X * 4.,
            copies: 1,
        })
        .unwrap();
    editor.set_selection([Element::Instance(instance)]);
    let mut app = App3d::new(editor);
    app.features.parametric.open = true;
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    for _ in 0..3 {
        frame(&ctx, &mut app, vec![]);
    }
    (ctx, app, instance, definition)
}
fn wider() -> Spec {
    Spec::Window { width: 2., height: 1.4, depth: 0.12, frame: 0.06, columns: 2 }
}

#[test]
fn panel_updates_selected_instance_or_all_linked_references_with_one_undo() {
    let (ctx, mut app, instance, definition) = fixture();
    click(&ctx, &mut app, "Edit selected component");
    assert_eq!(app.features.parametric.editing, Some(definition));
    let before = app.editor.doc().clone();
    let depth = app.editor.undo_depth();
    app.features.parametric.spec = wider();
    click(&ctx, &mut app, "Update selected instance");
    assert!(app.features.parametric.error.is_none(), "{:?}", app.features.parametric.error);
    assert_ne!(app.editor.doc().root.instances[&instance].definition, definition);
    assert_eq!(app.editor.doc().definitions[&definition].parametric, Some(Spec::default()));
    assert_eq!(app.editor.undo_depth(), depth + 1);
    app.editor.undo();
    assert_eq!(app.editor.doc(), &before);
    click(&ctx, &mut app, "Edit selected component");
    click(&ctx, &mut app, "All linked instances");
    assert!(app.features.parametric.update_linked);
    app.features.parametric.spec = wider();
    click(&ctx, &mut app, "Update 2 linked instances");
    assert_eq!(app.editor.doc().instance_count(definition), 2);
    assert_eq!(app.editor.doc().definitions[&definition].parametric, Some(wider()));
    app.editor.undo();
    assert_eq!(app.editor.doc(), &before);
}

#[test]
fn changing_selection_does_not_apply_the_old_parameter_draft_to_another_copy() {
    let (ctx, mut app, instance, _) = fixture();
    click(&ctx, &mut app, "Edit selected component");
    app.features.parametric.spec = wider();
    let other = *app.editor.doc().root.instances.keys().find(|id| **id != instance).unwrap();
    app.editor.set_selection([Element::Instance(other)]);
    let before = app.editor.doc().clone();
    let depth = app.editor.undo_depth();
    click(&ctx, &mut app, "Update selected instance");
    assert_eq!(app.editor.doc(), &before);
    assert_eq!(app.editor.undo_depth(), depth);
}

#[test]
fn panel_attaches_the_selected_architectural_component_with_one_undo() {
    let (ctx, mut app, instance, _) = fixture();
    let made = app
        .editor
        .apply(Command::DrawRectangle {
            corner: rysmo_math::DVec3::new(0., 2., 0.),
            u: rysmo_math::DVec3::X * 6.,
            v: rysmo_math::DVec3::Z * 5.,
            facing: None,
        })
        .unwrap();
    let face = made.created.iter().find_map(|e| if let Element::Face(id) = e { Some(*id) } else { None }).unwrap();
    app.editor.set_selection([Element::Instance(instance), Element::Face(face)]);
    let before = app.editor.doc().clone();
    let depth = app.editor.undo_depth();
    click(&ctx, &mut app, "Attach to selected rectangle and cut opening");
    assert!(app.features.parametric.error.is_none(), "{:?}", app.features.parametric.error);
    assert_eq!(app.editor.doc().root.instances[&instance].glued_to, Some(face));
    assert_eq!(app.editor.undo_depth(), depth + 1);
    assert!((app.editor.doc().effective_mesh(None).face_area(face) - (30. - 1.2 * 1.4)).abs() < 1e-8);
    app.editor.undo();
    assert_eq!(app.editor.doc(), &before);
}
