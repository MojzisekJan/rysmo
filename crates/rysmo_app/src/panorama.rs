//! CPU inspection of panorama images shared by renderer settings and previews.

use glam::Vec3;
use std::f32::consts::PI;

/// Estimate the brightest direction in the upper hemisphere of an environment panorama.
pub fn sun_direction(bytes: &[u8]) -> Option<Vec3> {
    let format = image::guess_format(bytes).ok()?;
    let linear = format == image::ImageFormat::Hdr;
    let mut image = image::load_from_memory_with_format(bytes, format).ok()?.to_rgb32f();
    const MAX_WIDTH: u32 = 512;
    if image.width() > MAX_WIDTH {
        image = image::imageops::resize(
            &image,
            MAX_WIDTH,
            (MAX_WIDTH * image.height() / image.width()).max(1),
            image::imageops::FilterType::Triangle,
        );
    }
    let (width, height) = image.dimensions();
    if width < 8 || height < 4 {
        return None;
    }
    let to_linear = |channel: f32| {
        if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
    };
    let luminance = |pixel: &image::Rgb<f32>| {
        let mut color = Vec3::from_array(pixel.0);
        if !linear {
            color = color.map(to_linear);
        }
        if color.is_finite() { color.dot(Vec3::new(0.2126, 0.7152, 0.0722)) } else { f32::NEG_INFINITY }
    };
    let (index, _) = image
        .pixels()
        .take((width * height / 2) as usize)
        .enumerate()
        .max_by(|a, b| luminance(a.1).total_cmp(&luminance(b.1)))?;
    let (x, y) = (index as u32 % width, index as u32 / width);
    let theta = (y as f32 + 0.5) / height as f32 * PI;
    let phi = ((x as f32 + 0.5) / width as f32 - 0.5) * 2. * PI;
    Some(Vec3::new(theta.sin() * phi.sin(), theta.cos(), -theta.sin() * phi.cos()))
}
