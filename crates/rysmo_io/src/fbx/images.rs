use rysmo_mesh::{ImageId, MaterialId};
use rysmo_model::Document;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct Textures {
    pub files: Vec<(String, Vec<u8>)>,
    pub materials: BTreeMap<MaterialId, usize>,
}

pub(super) fn linear(value: f64) -> f64 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}
fn srgb(value: f64) -> f64 {
    if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1. / 2.4) - 0.055 }
}

pub(super) fn prepare(
    doc: &Document,
    used: &BTreeSet<Option<MaterialId>>,
    warnings: &mut BTreeSet<String>,
) -> Result<Textures, String> {
    let mut result = Textures { files: vec![], materials: BTreeMap::new() };
    let mut variants: BTreeMap<(ImageId, [u32; 4]), usize> = BTreeMap::new();
    let mut decoded = 0u64;
    for id in used.iter().flatten() {
        let material = doc.materials.get(id).ok_or("FBX material is missing.")?;
        if material.color.iter().any(|v| !v.is_finite() || !(0. ..=1.).contains(v)) {
            return Err("Invalid FBX material colour.".into());
        }
        if material.name.contains('\0') {
            warnings.insert("NUL characters in object/material names were replaced.".into());
        }
        if material.glow != 0. || (rysmo_model::Pbr { tint_texture: false, ..material.pbr }) != Default::default() {
            warnings.insert(
                "FBX uses diffuse materials; advanced surface maps, alpha-cutoff and emissive lighting are omitted."
                    .into(),
            );
        }
        let Some(texture) = material.texture else { continue };
        let Some(image) = doc.images.get(&texture.image) else {
            warnings.insert("A missing texture was replaced by its material colour.".into());
            continue;
        };
        if !matches!(image.mime.as_str(), "image/png" | "image/jpeg") {
            return Err("FBX colour textures must be PNG or JPEG.".into());
        }
        let tint =
            if material.pbr.tint_texture { material.color[..3].try_into().expect("three channels") } else { [1.; 3] };
        let key = (texture.image, [tint[0], tint[1], tint[2], material.color[3]].map(f32::to_bits));
        let index = if let Some(index) = variants.get(&key) {
            *index
        } else {
            let (bytes, extension) = if tint == [1.; 3] && material.color[3] == 1. {
                (image.bytes.as_ref().clone(), if image.mime == "image/jpeg" { "jpg" } else { "png" })
            } else {
                let format = image::guess_format(&image.bytes).map_err(|e| e.to_string())?;
                if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
                    return Err("Invalid FBX texture format.".into());
                }
                let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&*image.bytes), format)
                    .into_dimensions()
                    .map_err(|e| e.to_string())?;
                let pixels = u64::from(width) * u64::from(height);
                decoded = decoded.checked_add(pixels).ok_or("FBX texture budget overflow.")?;
                if pixels > 16_777_216 || decoded > 33_554_432 {
                    return Err("FBX tint baking exceeds the texture pixel budget.".into());
                }
                let mut rgba =
                    image::load_from_memory_with_format(&image.bytes, format).map_err(|e| e.to_string())?.to_rgba8();
                let tint = tint.map(|v| linear(f64::from(v)));
                let channels: [[u8; 256]; 3] = std::array::from_fn(|channel| {
                    std::array::from_fn(|value| {
                        (srgb(linear(value as f64 / 255.) * tint[channel]) * 255.).round().clamp(0., 255.) as u8
                    })
                });
                let alpha: [u8; 256] =
                    std::array::from_fn(|value| (value as f32 * material.color[3]).round().clamp(0., 255.) as u8);
                for pixel in rgba.pixels_mut() {
                    for (channel, table) in channels.iter().enumerate() {
                        pixel.0[channel] = table[usize::from(pixel.0[channel])];
                    }
                    pixel.0[3] = alpha[usize::from(pixel.0[3])];
                }
                let mut bytes = std::io::Cursor::new(Vec::new());
                rgba.write_to(&mut bytes, image::ImageFormat::Png).map_err(|e| e.to_string())?;
                warnings.insert(
                    "Texture tint or opacity was baked into PNG companion images; original project images remain unchanged."
                        .into(),
                );
                (bytes.into_inner(), "png")
            };
            let index = result.files.len();
            let name = format!("texture-{index}-{:08x}.{extension}", crc32fast::hash(&bytes));
            result.files.push((name, bytes));
            variants.insert(key, index);
            index
        };
        result.materials.insert(*id, index);
    }
    Ok(result)
}
