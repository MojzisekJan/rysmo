//! Export an existing native or SKP model for independent format validation.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("Usage: export_exchange input.rysmo|input.skp output-directory".into());
    }
    let source = std::path::Path::new(&args[0]);
    let doc = if source.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("skp")) {
        rysmo_io::skp::read(&std::fs::read(source)?, Default::default())?.document
    } else {
        rysmo_io::load(&std::fs::read_to_string(source)?)?
    };
    let directory = std::path::Path::new(&args[1]);
    std::fs::create_dir_all(directory)?;
    let out = rysmo_io::collada::export(&doc);
    std::fs::write(directory.join("model.dae"), &out.dae)?;
    std::fs::write(directory.join("model.dxf"), rysmo_io::dxf::export(&doc))?;
    let mut files = out.images;
    for (name, bytes) in &files {
        std::fs::write(directory.join(name), bytes)?;
    }
    files.insert(0, ("model.dae".into(), out.dae.into_bytes()));
    std::fs::write(directory.join("model-collada.zip"), rysmo_io::archive::zip(&files)?)?;
    std::fs::write(
        directory.join("model.kmz"),
        rysmo_io::kmz::export(&doc, "Model", rysmo_io::kmz::Placement::default())?,
    )?;
    let output = rysmo_io::three_ds::export(&doc)?;
    let fbx_start = std::time::Instant::now();
    let fbx = rysmo_io::fbx::export(&doc)?;
    let fbx_micros = fbx_start.elapsed().as_micros();
    std::fs::write(directory.join("model.fbx"), &fbx.model)?;
    for (name, bytes) in &fbx.images {
        std::fs::write(directory.join(name), bytes)?;
    }
    std::fs::write(directory.join("fbx-warnings.json"), serde_json::to_string_pretty(&fbx.warnings)?)?;
    std::fs::write(
        directory.join("fbx-stats.json"),
        serde_json::to_string_pretty(
            &serde_json::json!({"nodes":fbx.nodes,"meshes":fbx.meshes,"stored_triangles":fbx.triangles,"model_bytes":fbx.model.len(),"export_microseconds":fbx_micros,"image_files":fbx.images.len()}),
        )?,
    )?;
    let fbx = fbx.download()?;
    if fbx.packaged {
        std::fs::write(directory.join("model-fbx.zip"), fbx.bytes)?;
    }
    std::fs::write(directory.join("model.3ds"), &output.model)?;
    for (name, bytes) in &output.images {
        std::fs::write(directory.join(name), bytes)?;
    }
    std::fs::write(directory.join("3ds-warnings.json"), serde_json::to_string_pretty(&output.warnings)?)?;
    let output = output.download()?;
    if output.packaged {
        std::fs::write(directory.join("model-3ds.zip"), output.bytes)?;
    }
    Ok(())
}
