// Three-band sky, as the GL renderer's `sky()`: ground, horizon haze, zenith, plus the
// sun's glint when `sun_weight` > 0.
fn sky_light(direction: vec3<f32>, roughness: f32, sun_weight: f32) -> vec3<f32> {
    let up = clamp(direction.z, -1.0, 1.0);
    let above = mix(frame.horizon.rgb, frame.sky.rgb, pow(clamp(up, 0.0, 1.0), 0.45));
    let below = mix(frame.horizon.rgb, frame.ground.rgb, pow(clamp(-up, 0.0, 1.0), 0.35));
    var result = select(below, above, up >= 0.0);
    if (sun_weight > 0.0) {
        let to_sun = normalize(-frame.light_dir.xyz);
        let alignment = clamp(dot(direction, to_sun), 0.0, 1.0);
        let sharpness = mix(2000.0, 8.0, clamp(roughness, 0.0, 1.0));
        result += frame.light_color.rgb * pow(alignment, sharpness) * (1.0 - roughness * 0.6) * sun_weight;
    }
    return result;
}

// A planetary sky with a small lookup for diffuse higher scattering orders.
fn sample_multiscattering(radius: f32, sun_zenith: f32) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(multiscattering_lut));
    let uv = vec2<f32>(clamp(sun_zenith * 0.5 + 0.5, 0.0, 1.0),
        clamp((radius - 6360000.0) / 100000.0, 0.0, 1.0));
    let position = uv * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(position));
    let weight = fract(position);
    let p00 = clamp(base, vec2<i32>(0), size - 1);
    let p10 = clamp(base + vec2<i32>(1, 0), vec2<i32>(0), size - 1);
    let p01 = clamp(base + vec2<i32>(0, 1), vec2<i32>(0), size - 1);
    let p11 = clamp(base + vec2<i32>(1, 1), vec2<i32>(0), size - 1);
    let top = mix(textureLoad(multiscattering_lut, p00, 0).rgb,
        textureLoad(multiscattering_lut, p10, 0).rgb, weight.x);
    let bottom = mix(textureLoad(multiscattering_lut, p01, 0).rgb,
        textureLoad(multiscattering_lut, p11, 0).rgb, weight.x);
    return mix(top, bottom, weight.y);
}

// Bevy 0.20's default Earth medium uses a 60 km falloff domain. Its exponential
// profile is normalized at ground level and reaches zero at the top of the domain.
fn atmosphere_exponential_density(altitude: f32, scale: f32) -> f32 {
    let p = clamp(1.0 - altitude / 60000.0, 0.0, 1.0);
    let negative_inverse_scale = -1.0 / scale;
    let exp_s = exp(negative_inverse_scale);
    return (exp((1.0 - p) * negative_inverse_scale) - exp_s) / (1.0 - exp_s);
}

fn atmosphere_ozone_density(altitude: f32) -> f32 {
    return max(1.0 - abs(altitude / 60000.0 - 0.75) / 0.15, 0.0);
}

fn atmospheric_sky_radiance(direction: vec3<f32>, camera_z: f32) -> vec3<f32> {
    let earth_radius = 6360000.0;
    let camera_height = max(camera_z / 1000.0, 0.0);
    let origin_radius = earth_radius + camera_height;
    let origin = vec3<f32>(0.0, 0.0, origin_radius);
    let ray = normalize(direction);
    // Work in Earth radii when finding the shell crossings. Subtracting |origin|²
    // from another ~4e13 m² value loses several bits near the horizon and produced
    // visibly different tangent rays on GL and Vulkan. Factoring these radius
    // differences in normalized space keeps the small shell thickness representable.
    let origin_unit = origin_radius / earth_radius;
    let atmosphere_unit = 1.0 + 60000.0 / earth_radius;
    let b = origin_unit * ray.z;
    let atmosphere_c = (origin_unit - atmosphere_unit) * (origin_unit + atmosphere_unit);
    let discriminant = b * b - atmosphere_c;
    if (discriminant <= 0.0) { return vec3<f32>(0.0); }
    var end = max(-b + sqrt(discriminant), 0.0) * earth_radius;
    let ground_c = (origin_unit - 1.0) * (origin_unit + 1.0);
    let ground_discriminant = b * b - ground_c;
    if (ground_discriminant >= 0.0) {
        let ground_hit = (-b - sqrt(ground_discriminant)) * earth_radius;
        if (ground_hit > 0.0) { end = min(end, ground_hit); }
    }
    if (end <= 0.0) { return vec3<f32>(0.0); }

    let sun = normalize(-frame.light_dir.xyz);
    let sun_daylight = smoothstep(-0.08, 0.08, sun.z);
    let sun_radiance = frame.light_color.rgb * (4.0 * sun_daylight);
    let beta_rayleigh = vec3<f32>(5.802e-6, 13.558e-6, 33.100e-6);
    let beta_mie_scattering = vec3<f32>(0.444e-6);
    let beta_mie_absorption = vec3<f32>(3.996e-6);
    let beta_ozone_absorption = vec3<f32>(0.650e-6, 1.881e-6, 0.085e-6);
    let scale_rayleigh = 8000.0;
    let scale_mie = 1200.0;
    let rayleigh_phase = 0.0596831 * (1.0 + pow(dot(ray, sun), 2.0));
    let g = 0.8;
    let g2 = g * g;
    let mie_phase = 0.0795775 * (1.0 - g2) /
        pow(max(1.0 + g2 - 2.0 * g * dot(ray, sun), 1e-3), 1.5);
    let step_length = end / 12.0;
    var view_transmittance = vec3<f32>(1.0);
    var radiance = vec3<f32>(0.0);
    for (var i = 0u; i < 12u; i += 1u) {
        let t = (f32(i) + 0.5) * step_length;
        // Avoid `length(position) - earth_radius`: near the horizon that subtracts
        // two ~6.36e6 m values to recover an altitude of only a few kilometres.
        // Compute the radial rise from the horizontal chord with the rationalized
        // square-root difference, which is better conditioned across GPU backends.
        let base_height = camera_height + ray.z * t;
        let base_radius = earth_radius + base_height;
        let horizontal_distance = length(ray.xy) * t;
        let radius = sqrt(base_radius * base_radius + horizontal_distance * horizontal_distance);
        let altitude = max(base_height + horizontal_distance * horizontal_distance /
            max(radius + base_radius, 1.0), 0.0);
        let density_rayleigh = atmosphere_exponential_density(altitude, 8.0 / 60.0);
        let density_mie = atmosphere_exponential_density(altitude, 1.2 / 60.0);
        let density_ozone = atmosphere_ozone_density(altitude);
        let up = vec3<f32>(ray.xy * t / radius, base_radius / radius);
        let sun_cosine = dot(up, sun);
        let sun_air_mass = 1.0 / max(sun_cosine + sqrt(sun_cosine * sun_cosine + 0.15), 0.035);
        let sun_optical = (beta_rayleigh * (scale_rayleigh * density_rayleigh)
            + (beta_mie_scattering + beta_mie_absorption) * (scale_mie * density_mie)
            + beta_ozone_absorption * (9000.0 * density_ozone)) * sun_air_mass;
        let sun_transmittance = exp(-sun_optical);
        let extinction = beta_rayleigh * density_rayleigh
            + (beta_mie_scattering + beta_mie_absorption) * density_mie
            + beta_ozone_absorption * density_ozone;
        let segment_transmittance = exp(-extinction * step_length);
        let midpoint_transmittance = (vec3<f32>(1.0) + segment_transmittance) * 0.5;
        let scattering = beta_rayleigh * (density_rayleigh * rayleigh_phase)
            + beta_mie_scattering * (density_mie * mie_phase);
        let local_scattering = beta_rayleigh * density_rayleigh + beta_mie_scattering * density_mie;
        let multiple_scattering = local_scattering * sample_multiscattering(radius, sun_cosine);
        radiance += view_transmittance * midpoint_transmittance * sun_transmittance
            * scattering * sun_radiance * step_length;
        radiance += view_transmittance * midpoint_transmittance * multiple_scattering * sun_radiance * step_length;
        view_transmittance *= segment_transmittance;
    }
    return min(radiance, vec3<f32>(65504.0));
}

// The procedural sky as seen, without the sun's disc: zenith, horizon haze warmed
// towards the sun at sunset, ground, dimmed at night, and the glow round the sun. What
// the view shows behind the geometry and what the environment map is made from.
fn sky_radiance(direction: vec3<f32>, camera_z: f32) -> vec3<f32> {
    if (frame.environment.w > 0.5) {
        return atmospheric_sky_radiance(direction, camera_z);
    }
    let up = clamp(direction.z, -1.0, 1.0);
    let elevation = sqrt(max(up, 0.0));
    let haze = 1.0 - clamp(-up * 4.0, 0.0, 1.0) * 0.12;
    // The Bevy host paints its gradient in sRGB into an sRGB cubemap; sampling then
    // decodes those interpolated texels to linear light. Reproduce that order here so
    // the visible sky and its IBL capture match the host instead of blending endpoints
    // in linear space, which makes mid-sky colours noticeably brighter.
    let horizon_srgb = linear_to_srgb(frame.horizon.rgb);
    let zenith_srgb = linear_to_srgb(frame.sky.rgb);
    return srgb_to_linear(mix(horizon_srgb, zenith_srgb, elevation) * haze);
}

// Full-resolution scene-linear panorama; wrap longitude and clamp at the poles.
fn panorama_radiance(environment_map: texture_2d<f32>, direction: vec3<f32>) -> vec3<f32> {
    let angle=atan2(direction.y,direction.x)-frame.environment.z;
    let uv=vec2<f32>(fract(angle/(2.0*PI)+0.5),acos(clamp(direction.z,-1.0,1.0))/PI);
    let size=vec2<i32>(textureDimensions(environment_map));
    let position=vec2<f32>(uv.x*f32(size.x)-0.5,clamp(uv.y*f32(size.y)-0.5,0.0,f32(size.y-1)));
    let base=vec2<i32>(floor(position));
    let weight=fract(position);
    let x0=((base.x%size.x)+size.x)%size.x;
    let x1=(x0+1)%size.x;
    let y0=clamp(base.y,0,size.y-1);
    let y1=min(y0+1,size.y-1);
    let a=mix(textureLoad(environment_map,vec2<i32>(x0,y0),0).rgb,textureLoad(environment_map,vec2<i32>(x1,y0),0).rgb,weight.x);
    let b=mix(textureLoad(environment_map,vec2<i32>(x0,y1),0).rgb,textureLoad(environment_map,vec2<i32>(x1,y1),0).rgb,weight.x);
    return min(mix(a,b,weight.y)*frame.environment.y,vec3<f32>(65504.0));
}
