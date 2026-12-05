//! Decoded material data owned by the renderer's public contract.
use std::sync::Arc;
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Image {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<u8>,
}
impl Image {
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, String> {
        if width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || u64::from(width) * u64::from(height) * 4 != pixels.len() as u64
        {
            return Err("Expected a bounded nonempty RGBA8 image".into());
        }
        Ok(Self { width, height, pixels })
    }
}
/// Host-provided, synchronous RGBA8 decoding. Native calls run on texture workers;
/// browser calls run within the renderer's frame budget. Files and asset stores stay in the host.
pub trait ImageSource: Send + Sync + std::fmt::Debug {
    fn pixels(&self) -> Result<Arc<[u8]>, String>;
}
#[derive(Debug, Clone)]
enum PixelStorage {
    Ready(Arc<[u8]>),
    Deferred(Arc<dyn ImageSource>),
}
impl PixelStorage {
    fn pixels(&self, width: u32, height: u32) -> Option<Arc<[u8]>> {
        let pixels = match self {
            Self::Ready(p) => p.clone(),
            Self::Deferred(source) => source.pixels().ok()?,
        };
        (pixels.len() as u64 == u64::from(width) * u64::from(height) * 4).then_some(pixels)
    }
}
fn dimensions(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        Err("Expected nonempty image dimensions up to 16384 pixels per side".into())
    } else {
        Ok(())
    }
}
#[derive(Debug, Clone)]
pub struct NormalMap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub flip_y: bool,
    pixels: Arc<PixelStorage>,
}
impl NormalMap {
    pub fn new(image: Image, flip_y: bool) -> Self {
        Self {
            width: image.width,
            height: image.height,
            pixels: Arc::new(PixelStorage::Ready(image.pixels.into())),
            flip_y,
        }
    }
    pub fn from_source(width: u32, height: u32, source: Arc<dyn ImageSource>, flip_y: bool) -> Result<Self, String> {
        dimensions(width, height)?;
        Ok(Self { width, height, pixels: Arc::new(PixelStorage::Deferred(source)), flip_y })
    }
    pub fn pixels(&self) -> Option<Arc<[u8]>> {
        self.pixels.pixels(self.width, self.height)
    }
}
#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub normal_map: Option<NormalMap>,
    pub model_pbr: Option<Arc<crate::material_pbr::ModelPbr>>,
    pixels: Arc<PixelStorage>,
    info: Arc<std::sync::OnceLock<PixelInfo>>,
}
impl Material {
    pub fn new(name: String, image: Image) -> Self {
        let info = std::sync::OnceLock::new();
        let _ = info.set(PixelInfo::of(&name, &image.pixels));
        Self {
            name,
            width: image.width,
            height: image.height,
            pixels: Arc::new(PixelStorage::Ready(image.pixels.into())),
            normal_map: None,
            model_pbr: None,
            info: Arc::new(info),
        }
    }
    pub fn from_source(
        name: String,
        width: u32,
        height: u32,
        source: Arc<dyn ImageSource>,
        preview: Option<PixelInfo>,
    ) -> Result<Self, String> {
        dimensions(width, height)?;
        let info = std::sync::OnceLock::new();
        if let Some(preview) = preview {
            let _ = info.set(preview);
        }
        Ok(Self {
            name,
            width,
            height,
            pixels: Arc::new(PixelStorage::Deferred(source)),
            normal_map: None,
            model_pbr: None,
            info: Arc::new(info),
        })
    }
    pub fn pixels(&self) -> Option<Arc<[u8]>> {
        let pixels = self.pixels.pixels(self.width, self.height)?;
        self.info.get_or_init(|| PixelInfo::of(&self.name, &pixels));
        Some(pixels)
    }
    pub fn info(&self) -> Option<PixelInfo> {
        self.info.get().copied()
    }
    pub fn average_color(&self) -> Option<[u8; 4]> {
        self.info().map(|i| i.average)
    }
    pub fn alpha(&self) -> Alpha {
        self.model_pbr.as_ref().map_or_else(|| self.info().map_or(Alpha::Opaque, |i| i.alpha), |p| p.alpha_mode)
    }
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
/// Per-face PBR factors, stored as percentages for stable material deduplication.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SurfaceMaterial {
    /// Roughness percentage, from glossy to matte.
    pub roughness: u8,
    /// Metallic percentage.
    pub metallic: u8,
    /// Emission intensity in hundredths, 0..800. Uses the albedo colour.
    pub emission: u16,
    /// Dielectric top-coat strength, as a percentage.
    pub clearcoat: u8,
    /// Top-coat perceptual roughness, as a percentage.
    pub coat_roughness: u8,
    /// Anisotropic GGX strength, as a percentage.
    pub anisotropy: u8,
    /// Anisotropy axis rotation in degrees (180-degree period), relative to the face UVs.
    pub anisotropy_rotation: u8,
    /// Sheen tint in sRGB.
    pub sheen_color: [u8; 3],
    /// Sheen perceptual roughness, as a percentage.
    pub sheen_roughness: u8,
}
fn default_coat_roughness() -> u8 {
    10
}
impl Default for SurfaceMaterial {
    fn default() -> Self {
        Self {
            roughness: 65,
            metallic: 0,
            emission: 0,
            clearcoat: 0,
            coat_roughness: default_coat_roughness(),
            anisotropy: 0,
            anisotropy_rotation: 0,
            sheen_color: [0; 3],
            sheen_roughness: 0,
        }
    }
}
impl SurfaceMaterial {
    /// Linear sheen tint and perceptual roughness.
    pub fn sheen(self) -> [f32; 4] {
        let [r, g, b] = self.sheen_color.map(|value| {
            let srgb = f32::from(value) / 255.0;
            if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) }
        });
        [r, g, b, f32::from(self.sheen_roughness.min(100)) / 100.0]
    }

    /// Clamped roughness, metallic and emission factors for rendering/export.
    pub fn factors(self) -> [f32; 3] {
        [
            self.roughness.min(100) as f32 / 100.0,
            self.metallic.min(100) as f32 / 100.0,
            self.emission.min(800) as f32 / 100.0,
        ]
    }
}

/// What a decode says about an image beyond its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelInfo {
    /// How its alpha channel is drawn.
    pub alpha: Alpha,
    /// The mean colour (averaged in linear light, stored as sRGB) and mean alpha: what a
    /// renderer shows until the texture itself is resident.
    pub average: [u8; 4],
}

impl PixelInfo {
    /// Works the alpha class and average colour out of RGBA pixels.
    pub fn of(name: &str, pixels: &[u8]) -> Self {
        PixelInfo { alpha: classify_alpha(name, pixels), average: average_color(pixels) }
    }
}

/// The mean of RGBA pixels: colour averaged in linear light, alpha plainly.
fn average_color(pixels: &[u8]) -> [u8; 4] {
    let texels = pixels.as_chunks::<4>().0;
    if texels.is_empty() {
        return [0, 0, 0, 0];
    }
    let lut: [f32; 256] = std::array::from_fn(|c| srgb_to_linear(c as u8));
    let mut sum = [0f64; 4];
    // A strided sample of a big image is as good an average as every texel.
    let step = (texels.len() / 65_536).max(1);
    let mut count = 0.0;
    for texel in texels.iter().step_by(step) {
        for c in 0..3 {
            sum[c] += f64::from(lut[texel[c] as usize]);
        }
        sum[3] += f64::from(texel[3]);
        count += 1.0;
    }
    let colour = |c: usize| linear_to_srgb((sum[c] / count) as f32);
    [colour(0), colour(1), colour(2), (sum[3] / count).round() as u8]
}

/// An sRGB-encoded byte in linear light, 0 to 1.
pub fn srgb_to_linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Linear light, 0 to 1, as an sRGB-encoded byte.
pub fn linear_to_srgb(c: f32) -> u8 {
    let c = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (c * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Alpha {
    /// Every texel is opaque; draw it the ordinary way.
    Opaque,
    /// Every texel is either fully opaque or fully clear -- a fence, a leaf, a decal.
    /// Drawn in the opaque pass with the clear texels cut away.
    Masked,
    /// Some texel is part-way clear -- glass, water. Drawn in a blended pass on top of
    /// the opaque scene.
    Blended,
}

/// Classifies an RGBA image by its pixel alpha channel.
fn classify_alpha(_name: &str, pixels: &[u8]) -> Alpha {
    let mut any_clear = false;
    let mut any_partial = false;
    for chunk in pixels.as_chunks::<4>().0 {
        match chunk[3] {
            255 => {}
            0 => any_clear = true,
            _ => {
                any_partial = true;
                break;
            }
        }
    }
    if any_partial {
        Alpha::Blended
    } else if any_clear {
        Alpha::Masked
    } else {
        Alpha::Opaque
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;
    #[derive(Debug)]
    struct Source {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        bytes: Vec<u8>,
    }
    impl ImageSource for Source {
        fn pixels(&self) -> Result<Arc<[u8]>, String> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(self.bytes.clone().into())
        }
    }
    #[test]
    fn deferred_image_metadata_does_not_decode_until_requested_and_is_shared_between_clones() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let material = Material::from_source(
            "glass".into(),
            1,
            1,
            Arc::new(Source { calls: calls.clone(), bytes: vec![20, 30, 40, 100] }),
            None,
        )
        .unwrap();
        let copy = material.clone();
        assert!(copy.info().is_none());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(&*copy.pixels().unwrap(), &[20, 30, 40, 100]);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(material.alpha(), Alpha::Blended);
        assert!(material.info().is_some());
    }
    #[test]
    fn invalid_provider_payload_is_rejected_before_texture_slicing() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let source = Arc::new(Source { calls, bytes: vec![255; 3] });
        assert!(Material::from_source("bad".into(), 1, 1, source.clone(), None).unwrap().pixels().is_none());
        assert!(NormalMap::from_source(1, 1, source, false).unwrap().pixels().is_none());
        assert!(Image::new(0, 1, vec![]).is_err());
        assert!(Image::new(2, 2, vec![255; 4]).is_err());
    }
}
