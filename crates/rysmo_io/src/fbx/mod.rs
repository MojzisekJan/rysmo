//! Binary FBX 7.4 static scenes, Y up, metres, hierarchy and shared geometry.
//! Node translations retain the tree; world linear transforms are baked into
//! mesh variants to retain shear and mirrored front winding without lossy TRS.
mod collect;
mod images;
mod write;

use rysmo_model::Document;
use std::collections::BTreeSet;

#[must_use]
pub struct Export {
    pub model: Vec<u8>,
    pub images: Vec<(String, Vec<u8>)>,
    pub warnings: Vec<String>,
    pub nodes: usize,
    pub meshes: usize,
    pub triangles: usize,
}

impl Export {
    pub fn download(self) -> Result<crate::bundle::Download, String> {
        crate::bundle::model("model.fbx", self.model, self.images, self.warnings)
    }
}

pub fn export(doc: &Document) -> Result<Export, String> {
    let mut scene = collect::scene(doc)?;
    let textures = images::prepare(doc, &scene.materials, &mut scene.warnings)?;
    let model = write::scene(doc, &scene, &textures)?;
    Ok(Export {
        model,
        images: textures.files,
        warnings: scene.warnings.into_iter().collect(),
        nodes: scene.nodes.len(),
        meshes: scene.geometries.len(),
        triangles: scene.geometries.iter().map(|g| g.indices.len() / 3).sum(),
    })
}

fn name(value: &str, warnings: &mut BTreeSet<String>) -> String {
    if value.contains('\0') {
        warnings.insert("NUL characters in object/material names were replaced.".into());
        value.replace('\0', "�")
    } else {
        value.into()
    }
}

fn y_up(value: rysmo_math::DVec3) -> [f64; 3] {
    [value.x, value.z, -value.y]
}

#[cfg(test)]
mod tests;
