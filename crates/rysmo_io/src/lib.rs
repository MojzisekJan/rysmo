//! Reading and writing files.
//!
//! - [`native`]: the `.rysmo` text format, JSON with one element per line and stable
//!   ids, described in `docs/file-format.md`.
//! - [`obj`]: Wavefront OBJ export with an MTL file.
//! - [`gltf`]: binary glTF (`.glb`) export.
//! - [`collada`]: COLLADA (`.dae`) with texture companions.
//! - [`kmz`]: KML geographic placement with packaged COLLADA and textures.
//! - [`three_ds`]: legacy 3DS triangle meshes with companion textures.
//! - [`dxf`]: ASCII DXF 3D faces and loose lines.
//! - [`print`]: STL and 3MF for 3D printing, and a printability check.
//!
//! Exports convert from Rysmo's Z-up coordinates to the Y-up convention of OBJ and
//! glTF and COLLADA. DXF, STL and 3MF retain Z-up coordinates.

#![forbid(unsafe_code)]

pub mod archive;
pub mod atomic;
pub mod bundle;
pub mod collada;
pub mod collection;
pub mod drawing;
pub mod dxf;
mod exchange;
pub mod fbx;
pub mod gltf;
pub mod import;
pub mod kmz;
pub mod native;
pub mod obj;
pub mod print;
mod repair;
pub mod skp;
pub mod three_ds;

pub use native::{load, save};

#[derive(Debug, thiserror::Error)]
pub enum IoError {
    #[error("this is not a Rysmo file: {0}")]
    Format(String),
    #[error("the file is version {0}; this build reads up to version {max}", max = native::VERSION)]
    Version(u32),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Mesh(#[from] rysmo_mesh::MeshError),
}

/// Model (Z up) to export (Y up) coordinates.
pub(crate) fn y_up(p: rysmo_math::DVec3) -> [f32; 3] {
    [p.x as f32, p.z as f32, -p.y as f32]
}

/// Escapes text for XML. Control characters that XML cannot hold become spaces.
pub(crate) fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' | '\n' | '\r' => out.push(c),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod divide_tests {
    #[test]
    fn divided_boundaries_survive_native_round_trip() {
        use rysmo_math::DVec3;
        use rysmo_model::{Command, Editor};
        let mut editor = Editor::new();
        editor
            .apply(Command::DrawRectangle {
                corner: DVec3::ZERO,
                u: DVec3::X * 8.,
                v: DVec3::Y * 4.,
                facing: Some(DVec3::Z),
            })
            .unwrap();
        let edge = editor.mesh().edges().next().unwrap().0;
        editor.apply(Command::DivideEdges { edges: vec![edge], segments: 7 }).unwrap();
        let source = crate::save(editor.doc());
        let loaded = crate::load(&source).unwrap();
        assert_eq!(crate::save(&loaded), source);
        loaded.root.mesh.validate().unwrap();
        assert_eq!(loaded.root.mesh.edge_count(), 10);
        assert_eq!(loaded.root.mesh.face_count(), 1);
    }
}

#[cfg(test)]
mod topology_tools_tests;

#[cfg(test)]
mod selection_placement_check_tests;

pub mod report;

pub mod sheets;

#[cfg(test)]
mod input_validation_tests;

#[cfg(test)]
mod persistence_regression_tests;

#[cfg(test)]
mod architectural_attachment_tests;

#[cfg(test)]
mod exchange_regression_tests;
