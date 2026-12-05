//! Small, renderer-lifetime lookup for the diffuse orders of Earth's atmosphere.
//!
//! The view shader already integrates direct Rayleigh/Mie scattering. This table adds
//! the energy returned to the atmosphere by later scattering orders, so sky capture,
//! image-based lighting and the visible sky use the same result.

use std::f32::consts::TAU;

use half::f16;

const WIDTH: u32 = 32;
const HEIGHT: u32 = 32;
const DIRECTIONS: u32 = 64;
const STEPS: u32 = 20;
const INNER_RADIUS: f32 = 6_360_000.0;
const ATMOSPHERE_HEIGHT: f32 = 60_000.0;
const OUTER_RADIUS: f32 = INNER_RADIUS + ATMOSPHERE_HEIGHT;
const GROUND_ALBEDO: f32 = 0.3;
const RAYLEIGH_FALLOFF: f32 = 8.0 / 60.0;
const MIE_FALLOFF: f32 = 1.2 / 60.0;
const RAYLEIGH: [f32; 3] = [5.802e-6, 13.558e-6, 33.100e-6];
const MIE_SCATTERING: f32 = 0.444e-6;
const MIE_ABSORPTION: f32 = 3.996e-6;
const OZONE_ABSORPTION: [f32; 3] = [0.650e-6, 1.881e-6, 0.085e-6];
const INV_FOUR_PI: f32 = 1.0 / (4.0 * std::f32::consts::PI);

pub(crate) struct MultipleScattering {
    _texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    ready: bool,
}

impl MultipleScattering {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Rysmo atmospheric multiple scattering"),
            size: wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &vec![0; (WIDTH * HEIGHT * 8) as usize],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(WIDTH * 8), rows_per_image: Some(HEIGHT) },
            texture.size(),
        );
        let view = texture.create_view(&Default::default());
        Self { _texture: texture, view, ready: false }
    }

    pub fn ensure_ready(&mut self, queue: &wgpu::Queue) {
        if self.ready {
            return;
        }
        let radiance = precompute();
        let bytes: Vec<u8> = radiance
            .iter()
            .flat_map(|rgb| rgb.iter().copied().chain([1.0]).flat_map(|value| f16::from_f32(value).to_le_bytes()))
            .collect();
        queue.write_texture(
            self._texture.as_image_copy(),
            &bytes,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(WIDTH * 8), rows_per_image: Some(HEIGHT) },
            self._texture.size(),
        );
        self.ready = true;
    }
}

fn precompute() -> Vec<[f32; 3]> {
    (0..HEIGHT)
        .flat_map(|y| {
            let radius = INNER_RADIUS + (y as f32 + 0.5) / HEIGHT as f32 * (OUTER_RADIUS - INNER_RADIUS);
            (0..WIDTH).map(move |x| {
                let sun_mu = (x as f32 + 0.5) / WIDTH as f32 * 2.0 - 1.0;
                multiscatter_at(radius, sun_mu)
            })
        })
        .collect()
}

fn multiscatter_at(radius: f32, sun_mu: f32) -> [f32; 3] {
    let sun = [(1.0 - sun_mu * sun_mu).max(0.0).sqrt(), 0.0, sun_mu];
    let mut total_l2 = [0.0; 3];
    let mut total_f_ms = [0.0; 3];

    for index in 0..DIRECTIONS {
        let uv = [fract(0.5 + index as f32 * 1.324_718), fract(0.5 + index as f32 * 1.754_878)];
        let phi = TAU * uv[1];
        let sin_lambda = 2.0 * uv[0] - 1.0;
        let cos_lambda = (1.0 - sin_lambda * sin_lambda).max(0.0).sqrt();
        let ray = [cos_lambda * phi.cos(), cos_lambda * phi.sin(), sin_lambda];
        let mu_view = ray[2];
        let t_max = ray_distance(radius, mu_view);
        let dt = t_max / STEPS as f32;
        let mut throughput = [1.0; 3];
        let mut l2 = [0.0; 3];
        let mut f_ms = [0.0; 3];

        for step in 0..STEPS {
            let t = dt * (step as f32 + 0.5);
            let position = [ray[0] * t, ray[1] * t, radius + ray[2] * t];
            let local_r = length(position);
            let up = normalize(position);
            let altitude = (local_r - INNER_RADIUS).max(0.0);
            let scattering = scattering_at(altitude);
            let extinction = extinction_at(altitude);
            let local_mu = dot(up, sun);
            let sun_visibility = if ray_intersects_ground(local_r, local_mu) {
                [0.0; 3]
            } else {
                transmittance_to_top(local_r, local_mu)
            };
            let segment_transmittance = extinction.map(|value| (-value * dt).exp());

            for channel in 0..3 {
                let integral = (1.0 - segment_transmittance[channel]) / extinction[channel].max(1e-20);
                f_ms[channel] += throughput[channel] * scattering[channel] * integral;
                l2[channel] +=
                    throughput[channel] * scattering[channel] * sun_visibility[channel] * INV_FOUR_PI * integral;
                throughput[channel] *= segment_transmittance[channel];
            }
        }

        if ray_intersects_ground(radius, mu_view) {
            let ground_t = ray_distance(radius, mu_view);
            let ground_point = [ray[0] * ground_t, ray[1] * ground_t, radius + ray[2] * ground_t];
            let ground_up = normalize(ground_point);
            let sun_mu_at_ground = dot(ground_up, sun);
            if sun_mu_at_ground > 0.0 {
                let sun_visibility = transmittance_to_top(INNER_RADIUS, sun_mu_at_ground);
                for channel in 0..3 {
                    l2[channel] += throughput[channel] * sun_visibility[channel] * sun_mu_at_ground * GROUND_ALBEDO;
                }
            }
        }

        for channel in 0..3 {
            total_l2[channel] += l2[channel] / DIRECTIONS as f32;
            total_f_ms[channel] += f_ms[channel] / DIRECTIONS as f32;
        }
    }

    std::array::from_fn(|channel| (total_l2[channel] / (1.0 - total_f_ms[channel]).max(0.02)).clamp(0.0, 16.0))
}

fn scattering_at(altitude: f32) -> [f32; 3] {
    let rayleigh_density = exponential_falloff(altitude, RAYLEIGH_FALLOFF);
    let mie_density = exponential_falloff(altitude, MIE_FALLOFF);
    std::array::from_fn(|channel| RAYLEIGH[channel] * rayleigh_density + MIE_SCATTERING * mie_density)
}

fn extinction_at(altitude: f32) -> [f32; 3] {
    let rayleigh_density = exponential_falloff(altitude, RAYLEIGH_FALLOFF);
    let mie_density = exponential_falloff(altitude, MIE_FALLOFF);
    let ozone_density = (1.0 - ((altitude / ATMOSPHERE_HEIGHT - 0.75).abs() / 0.15)).max(0.0);
    std::array::from_fn(|channel| {
        RAYLEIGH[channel] * rayleigh_density
            + (MIE_SCATTERING + MIE_ABSORPTION) * mie_density
            + OZONE_ABSORPTION[channel] * ozone_density
    })
}

fn exponential_falloff(altitude: f32, scale: f32) -> f32 {
    let p = (1.0 - altitude / ATMOSPHERE_HEIGHT).clamp(0.0, 1.0);
    let negative_inverse_scale = -1.0 / scale;
    let exp_s = negative_inverse_scale.exp();
    (((1.0 - p) * negative_inverse_scale).exp() - exp_s) / (1.0 - exp_s)
}

fn transmittance_to_top(radius: f32, mu: f32) -> [f32; 3] {
    let distance =
        (-radius * mu + (radius * radius * (mu * mu - 1.0) + OUTER_RADIUS * OUTER_RADIUS).max(0.0).sqrt()).max(0.0);
    let dt = distance / STEPS as f32;
    let mut optical_depth = [0.0; 3];
    for step in 0..STEPS {
        let t = dt * (step as f32 + 0.5);
        let local_r = (radius * radius + t * t + 2.0 * radius * mu * t).max(0.0).sqrt();
        let scattering = extinction_at((local_r - INNER_RADIUS).max(0.0));
        for channel in 0..3 {
            optical_depth[channel] += scattering[channel] * dt;
        }
    }
    optical_depth.map(|depth| (-depth).exp())
}

fn ray_distance(radius: f32, mu: f32) -> f32 {
    let discriminant_top = (radius * radius * (mu * mu - 1.0) + OUTER_RADIUS * OUTER_RADIUS).max(0.0);
    let top = -radius * mu + discriminant_top.sqrt();
    if !ray_intersects_ground(radius, mu) {
        return top.max(0.0);
    }
    let discriminant_ground = (radius * radius * (mu * mu - 1.0) + INNER_RADIUS * INNER_RADIUS).max(0.0);
    let ground = -radius * mu - discriminant_ground.sqrt();
    if ground > 0.0 { ground.min(top) } else { top }
}

fn ray_intersects_ground(radius: f32, mu: f32) -> bool {
    mu < 0.0 && radius * radius * (mu * mu - 1.0) + INNER_RADIUS * INNER_RADIUS >= 0.0
}

fn fract(value: f32) -> f32 {
    value - value.floor()
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(v: [f32; 3]) -> f32 {
    dot(v, v).sqrt()
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = length(v).max(1e-20);
    v.map(|value| value / length)
}

#[cfg(test)]
mod tests {
    use super::{HEIGHT, WIDTH, exponential_falloff, multiscatter_at, precompute};

    #[test]
    fn earth_density_profiles_match_bevy_default_medium() {
        let rayleigh = 8.0 / 60.0;
        let mie = 1.2 / 60.0;
        assert!((exponential_falloff(0.0, rayleigh) - 1.0).abs() < 1e-6);
        assert!((exponential_falloff(8_000.0, rayleigh) - 0.368).abs() < 0.002);
        assert!((exponential_falloff(1_200.0, mie) - 0.368).abs() < 0.002);
        assert_eq!(exponential_falloff(60_000.0, rayleigh), 0.0);
    }

    #[test]
    fn lookup_is_finite_nonnegative_and_changes_with_sun_angle_and_height() {
        let zenith = multiscatter_at(6_360_000.0, 0.9);
        let horizon = multiscatter_at(6_360_000.0, 0.0);
        let high_altitude = multiscatter_at(6_420_000.0, 0.9);
        for value in zenith.into_iter().chain(horizon).chain(high_altitude) {
            assert!(value.is_finite() && value >= 0.0);
        }
        assert_ne!(zenith, horizon);
        assert_ne!(zenith, high_altitude);
    }

    #[test]
    fn precompute_returns_the_expected_texture_extent() {
        let values = precompute();
        assert_eq!(values.len(), (WIDTH * HEIGHT) as usize);
        assert!(values.iter().flatten().all(|value| value.is_finite() && *value >= 0.0));
    }
}
