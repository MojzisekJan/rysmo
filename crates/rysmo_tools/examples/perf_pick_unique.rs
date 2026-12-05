//! CPU-only first and repeated picks over many independent meshes. No renderer/GPU work.
use rysmo_infer::Pick;
use rysmo_math::{DMat4, DVec2, DVec3, OrbitCamera};
use rysmo_model::{Command, Definition, DefinitionId, Document, Editor, Instance, InstanceId};
use rysmo_tools::{Ctx, Modifiers, ToolBox};
use std::{hint::black_box, time::Instant};

const INSTANCES: usize = 4_000;
const WARMUPS: usize = 3;
const SAMPLES: usize = 21;

fn document() -> Document {
    let mut cube = Editor::new();
    cube.apply(Command::DrawRectangle { corner: DVec3::ZERO, u: DVec3::X, v: DVec3::Y, facing: None }).unwrap();
    let face = cube.mesh().faces().next().unwrap().0;
    cube.apply(Command::PushPull { face, distance: 1., keep_base: false }).unwrap();

    let mut doc = Document::new();
    for index in 0..INSTANCES {
        let definition = DefinitionId(doc.reserve_id());
        let mesh = cube.mesh().with_fresh_ids(|| doc.reserve_id()).unwrap();
        doc.definitions.insert(definition, Definition { mesh, ..Default::default() }.into());

        let id = InstanceId(doc.reserve_id());
        doc.root_mut().instances.insert(
            id,
            Instance {
                definition,
                transform: DMat4::from_translation(DVec3::new((index % 64) as f64 * 2., (index / 64) as f64 * 2., 0.)),
                name: String::new(),
                tag: None,
                material: None,
                hidden: false,
                glued_to: None,
                attributes: Default::default(),
            },
        );
    }
    doc
}

fn summarize(label: &str, samples: &mut [f64]) {
    samples.sort_by(f64::total_cmp);
    println!("{label}_median_ms={:.6} {label}_p95_ms={:.6}", samples[10], samples[19]);
}

fn timed_pick(tools: &ToolBox, editor: &Editor, ctx: &Ctx<'_>) -> f64 {
    let start = Instant::now();
    let pick = tools.pick_full(editor, ctx);
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.;
    assert!(matches!(pick, Pick::Element(_)), "stress fixture should hit a model element, got {pick:?}");
    black_box(pick);
    elapsed_ms
}

fn main() {
    let view = OrbitCamera { target: DVec3::new(64., 64., 0.), distance: 160., ..Default::default() }
        .view(DVec2::new(1600., 1000.));
    let ctx = Ctx { view: &view, cursor: DVec2::new(800., 500.), modifiers: Modifiers::default(), scale: 1. };
    println!(
        "instances={INSTANCES} unique_meshes={INSTANCES} expanded_faces={} warmups={WARMUPS} samples={SAMPLES} debug_assertions={}",
        INSTANCES * 6,
        cfg!(debug_assertions),
    );

    let mut cold = Vec::with_capacity(SAMPLES);
    for sample in 0..WARMUPS + SAMPLES {
        // Recreate every mesh and editor cache before timing, so this is a genuine
        // first pick for the document rather than a reset of only the tool cache.
        let editor = Editor::with_document(document());
        let tools = ToolBox::default();
        let elapsed_ms = timed_pick(&tools, &editor, &ctx);
        if sample >= WARMUPS {
            cold.push(elapsed_ms);
        }
    }
    summarize("cold_first_pick", &mut cold);

    let editor = Editor::with_document(document());
    let tools = ToolBox::default();
    let _ = timed_pick(&tools, &editor, &ctx);
    for _ in 0..WARMUPS {
        let _ = timed_pick(&tools, &editor, &ctx);
    }
    let mut warm = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        warm.push(timed_pick(&tools, &editor, &ctx));
    }
    summarize("warm_pick", &mut warm);
}
