//! Immutable shader modules shared by live renderers on the same device and thread.
//! Weak entries do not keep a closed renderer or its GPU device alive.

use std::{
    cell::RefCell,
    sync::{Arc, Weak},
};

pub(super) struct ShaderModules {
    device: wgpu::Device,
    gl_compat: bool,
    pub(super) scene: wgpu::ShaderModule,
    pub(super) shadow: wgpu::ShaderModule,
    pub(super) post: wgpu::ShaderModule,
    pub(super) overlay: wgpu::ShaderModule,
    pub(super) sprite: wgpu::ShaderModule,
    pub(super) ao: wgpu::ShaderModule,
    pub(super) bloom: wgpu::ShaderModule,
    pub(super) ibl: wgpu::ShaderModule,
    pub(super) ssr: wgpu::ShaderModule,
    pub(super) taa: wgpu::ShaderModule,
}

thread_local! {
    static CACHE: RefCell<Vec<Weak<ShaderModules>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn get(device: &wgpu::Device, gl_compat: bool) -> Arc<ShaderModules> {
    let found = CACHE.with(|cache| {
        let mut entries = cache.borrow_mut();
        entries.retain(|entry| entry.strong_count() > 0);
        entries.iter().find_map(|entry| {
            entry.upgrade().filter(|modules| modules.device == *device && modules.gl_compat == gl_compat)
        })
    });
    if let Some(modules) = found {
        return modules;
    }
    // Release the RefCell borrow before calling into the backend.
    let modules = Arc::new(ShaderModules::new(device, gl_compat));
    CACHE.with(|cache| cache.borrow_mut().push(Arc::downgrade(&modules)));
    modules
}

impl ShaderModules {
    fn new(device: &wgpu::Device, gl_compat: bool) -> Self {
        let scene_source = scene_source(gl_compat);
        let post_source = depth_shader(include_str!("shaders/post.wgsl"), "depth", "depth_read", 12, gl_compat);
        let ao_source = depth_shader(include_str!("shaders/ao.wgsl"), "depth_texture", "depth_read", 3, gl_compat);
        let ssr_source = depth_shader(include_str!("shaders/ssr.wgsl"), "scene_depth", "depth_read", 8, gl_compat);
        let taa_source = depth_shader(include_str!("shaders/taa.wgsl"), "depth_texture", "depth_read", 7, gl_compat);
        let shadow_source = table_access_shader(
            include_str!("shaders/shadow.wgsl"),
            &[
                ("objects[v.object & 0x00ffffffu]", "object_at(v.object & 0x00ffffffu)"),
                ("materials[in.material]", "material_at(in.material)"),
            ],
            gl_compat,
        );
        let post_source = table_access_shader(&post_source, &[("objects[id - 1u]", "object_at(id - 1u)")], gl_compat);
        let lighting_source =
            table_access_shader(include_str!("shaders/lighting.wgsl"), &[("probes[i]", "probe_at(i)")], gl_compat);
        let scene_source = table_access_shader(
            &scene_source,
            &[
                ("objects[slot]", "object_at(slot)"),
                ("materials[in.ids.z]", "material_at(in.ids.z)"),
                ("light_clusters[light_cluster(pixel, depth)]", "light_cluster_at(light_cluster(pixel, depth))"),
                ("lights[light_indices[cluster.x + i]]", "light_at(light_index_at(cluster.x + i))"),
            ],
            gl_compat,
        );
        let scene_module = module(
            device,
            "render_wgpu scene",
            &[
                include_str!("shaders/environment.wgsl"),
                &lighting_source,
                include_str!("shaders/material_sample.wgsl"),
                include_str!("shaders/surface_grid.wgsl"),
                &scene_source,
            ],
            gl_compat,
        );
        let shadow_module = module(
            device,
            "render_wgpu shadow",
            &[include_str!("shaders/material_sample.wgsl"), &shadow_source],
            gl_compat,
        );
        let post_module =
            module(device, "render_wgpu post", &[include_str!("shaders/surface_grid.wgsl"), &post_source], gl_compat);
        let overlay_module = module(device, "render_wgpu overlay", &[include_str!("shaders/overlay.wgsl")], gl_compat);
        let sprite_module = module(device, "render_wgpu sprite", &[include_str!("shaders/sprite.wgsl")], gl_compat);
        let ao_module = module(device, "render_wgpu ao", &[&ao_source], gl_compat);
        let bloom_module = module(device, "render_wgpu bloom", &[include_str!("shaders/bloom.wgsl")], gl_compat);
        let ibl_module = module(
            device,
            "render_wgpu ibl",
            &[include_str!("shaders/environment.wgsl"), include_str!("shaders/ibl.wgsl")],
            gl_compat,
        );
        let ssr_module = module(device, "render_wgpu ssr", &[&lighting_source, &ssr_source], gl_compat);
        let taa_module = module(device, "render_wgpu taa", &[&taa_source], gl_compat);

        Self {
            device: device.clone(),
            gl_compat,
            scene: scene_module,
            shadow: shadow_module,
            post: post_module,
            overlay: overlay_module,
            sprite: sprite_module,
            ao: ao_module,
            bloom: bloom_module,
            ibl: ibl_module,
            ssr: ssr_module,
            taa: taa_module,
        }
    }
}

fn common_source(gl_compat: bool) -> String {
    let source = include_str!("shaders/common.wgsl");
    if !gl_compat {
        return source
            .replace(
                "@group(0) @binding(3) var<storage,read> probes:array<LocalProbe>;",
                "@group(0) @binding(3) var<storage,read> probes:array<LocalProbe>;\nfn object_at(i:u32)->Object{return objects[i];}\nfn material_at(i:u32)->Material{return materials[i];}\nfn probe_at(i:u32)->LocalProbe{return probes[i];}",
            );
    }
    let source = source
        .replace("@group(0) @binding(1) var<storage, read> objects: array<Object>;", "")
        .replace("@group(0) @binding(2) var<storage, read> materials: array<Material>;", "")
        .replace("@group(0) @binding(3) var<storage,read> probes:array<LocalProbe>;", "");
    format!(
        r#"{source}
@group(0) @binding(4) var packed_tables: texture_2d<u32>;
fn table_word(word:u32)->u32 {{
    let width=u32(textureDimensions(packed_tables).x);
    let texel=word/4u;
    let xy=vec2<i32>(i32(texel%width),i32(texel/width));
    return textureLoad(packed_tables,xy,0)[word%4u];
}}
fn table_f32(word:u32)->f32 {{return bitcast<f32>(table_word(word));}}
fn table_vec4(word:u32)->vec4<f32> {{return vec4<f32>(table_f32(word),table_f32(word+1u),table_f32(word+2u),table_f32(word+3u));}}
fn object_at(index:u32)->Object {{
    let base=frame.table_objects.x+index*frame.table_objects.z;
    return Object(table_word(base),table_word(base+1u),table_word(base+2u),table_word(base+3u));
}}
fn material_at(index:u32)->Material {{
    let base=frame.table_materials.x+index*frame.table_materials.z;
    return Material(vec2<f32>(table_f32(base),table_f32(base+1u)),table_word(base+2u),table_word(base+3u),
        table_vec4(base+4u),table_vec4(base+8u),table_vec4(base+12u),table_vec4(base+16u),
        table_vec4(base+20u),table_vec4(base+24u));
}}
fn probe_at(index:u32)->LocalProbe {{
    let base=frame.table_probes.x+index*frame.table_probes.z;
    var probe:LocalProbe;
    probe.position=table_vec4(base);
    probe.half_size=table_vec4(base+4u);
    probe.params=table_vec4(base+8u);
    for (var i=0u;i<9u;i+=1u) {{probe.sh[i]=table_vec4(base+12u+i*4u);}}
    return probe;
}}
"#
    )
}

fn table_access_shader(source: &str, replacements: &[(&str, &str)], gl_compat: bool) -> String {
    if !gl_compat {
        return source.to_owned();
    }
    let mut result = source.to_owned();
    for (from, to) in replacements {
        assert!(result.contains(from), "missing shader table access: {from}");
        result = result.replace(from, to);
    }
    result
}

const PCSS_DEFAULT: &str = r#"
    var blocker_sum=0.0;
    var blockers=0.0;
    if (frame.shadow.z>0.0) {
        for (var i=0u;i<16u;i+=1u) {
            let q=clamp(vec2<i32>((uv+shadow_tap(i)*search_uv)*vec2<f32>(dimensions)),vec2<i32>(0),dimensions-1);
            let tap_uv=(vec2<f32>(q)+0.5)/vec2<f32>(dimensions);
            let stored=textureLoad(shadow_map,q,i32(cascade),0)-dot(gradient,tap_uv-uv);
            if (stored<reference) {blocker_sum+=stored;blockers+=1.0;}
        }
    }
    var penumbra=0.5;
    if (blockers>0.0) {
        let separation=max(reference-blocker_sum/blockers,0.0)*depth_range;
        penumbra=clamp(separation*angular_radius/max(texel,0.0001),0.5,24.0);
    }
"#;

const PCSS_GL: &str = r#"
    // GL currently has no portable raw depth read for the blocker search. Keep the
    // same minimum PCF footprint until a compatible blocker-depth representation is
    // available; the final shadow filter remains the renderer's normal comparison PCF.
    let penumbra=0.5;
"#;

const SCENE_DEPTH_GL: &str = r#"
fn scene_depth_read(p: vec2<i32>) -> f32 {
    let dimensions = vec2<f32>(textureDimensions(scene_depth));
    let uv = (vec2<f32>(p) + 0.5) / dimensions;
    var low = 0.0;
    var high = 1.0;
    // GL can compare-sample depth textures but cannot load their raw depth value.
    // A short binary search reconstructs enough precision for contact-shadow rays.
    for (var i = 0u; i < 8u; i += 1u) {
        let mid = (low + high) * 0.5;
        if (textureSampleCompareLevel(scene_depth, shadow_sampler, uv, mid) > 0.5) {
            low = mid;
        } else {
            high = mid;
        }
    }
    return (low + high) * 0.5;
}
"#;

fn scene_source(gl_compat: bool) -> String {
    let source = include_str!("shaders/scene.wgsl");
    let replacement = if gl_compat { PCSS_GL } else { PCSS_DEFAULT };
    assert_eq!(source.matches("// PCSS_BLOCKER_SEARCH").count(), 1, "the PCSS shader variant marker must be unique");
    let depth_read = if gl_compat { "let d = scene_depth_read(q);" } else { "let d = textureLoad(scene_depth, q, 0);" };
    assert_eq!(source.matches("// SCENE_DEPTH_READ").count(), 1, "scene-depth read marker must be unique");
    assert_eq!(source.matches("// SCENE_DEPTH_HELPER").count(), 1, "scene-depth helper marker must be unique");
    let source = source
        .replace("// PCSS_BLOCKER_SEARCH", replacement)
        .replace("// SCENE_DEPTH_READ", depth_read)
        .replace("// SCENE_DEPTH_HELPER", if gl_compat { SCENE_DEPTH_GL } else { "" });
    if !gl_compat {
        return source;
    }
    let source = source
        .replace("@group(2) @binding(7) var<storage, read> lights: array<Light>;", "")
        .replace("@group(2) @binding(8) var<storage, read> light_clusters: array<vec2<u32>>;", "")
        .replace("@group(2) @binding(9) var<storage, read> light_indices: array<u32>;", "");
    let helper = r#"
fn light_at(index:u32)->Light {
    let base=frame.table_lights.x+index*frame.table_lights.z;
    return Light(table_vec4(base),table_vec4(base+4u),table_vec4(base+8u),table_vec4(base+12u));
}
fn light_cluster_at(index:u32)->vec2<u32> {
    let base=frame.table_clusters.x+index*frame.table_clusters.z;
    return vec2<u32>(table_word(base),table_word(base+1u));
}
fn light_index_at(index:u32)->u32 {
    return table_word(frame.table_light_indices.x+index*frame.table_light_indices.z);
}
"#;
    source.replace("// LIGHT_TABLE_HELPERS", helper)
}

fn depth_shader(source: &str, texture: &str, function: &str, sampler_binding: u32, gl_compat: bool) -> String {
    if !gl_compat {
        return source.to_owned();
    }
    let needle = format!("textureLoad({texture},");
    let mut output = String::with_capacity(source.len() + 900);
    let mut rest = source;
    let mut replaced = 0;
    while let Some(start) = rest.find(&needle) {
        output.push_str(&rest[..start]);
        let call_start = start + "textureLoad(".len();
        let Some(end) = call_end(rest, call_start) else {
            output.push_str(&rest[start..]);
            return output;
        };
        let args = &rest[call_start..end];
        let Some((image, rest_args)) = split_first_arg(args) else {
            output.push_str(&rest[start..end + 1]);
            rest = &rest[end + 1..];
            continue;
        };
        let Some((coordinate, mip)) = split_first_arg(rest_args) else {
            output.push_str(&rest[start..end + 1]);
            rest = &rest[end + 1..];
            continue;
        };
        if image.trim() == texture && mip.trim() == "0" {
            output.push_str(function);
            output.push('(');
            output.push_str(coordinate.trim());
            output.push(')');
            replaced += 1;
        } else {
            output.push_str(&rest[start..end + 1]);
        }
        rest = &rest[end + 1..];
    }
    output.push_str(rest);
    assert!(replaced > 0, "GL depth variant did not find any reads from {texture}");
    output.insert_str(
        0,
        &format!(
            r#"@group(1) @binding({sampler_binding}) var depth_compare_sampler: sampler_comparison;
fn {function}(pixel: vec2<i32>) -> f32 {{
    let size = vec2<f32>(textureDimensions({texture}));
    let uv = (vec2<f32>(pixel) + 0.5) / size;
    var low = 0.0;
    var high = 1.0;
    for (var i = 0u; i < 8u; i += 1u) {{
        let mid = (low + high) * 0.5;
        if (textureSampleCompareLevel({texture}, depth_compare_sampler, uv, mid) > 0.5) {{ low = mid; }} else {{ high = mid; }}
    }}
    return (low + high) * 0.5;
}}
"#
        ),
    );
    output
}

fn call_end(source: &str, start: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (offset, ch) in source[start..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(start + offset),
            ')' => depth -= 1,
            _ => (),
        }
    }
    None
}

fn split_first_arg(args: &str) -> Option<(&str, &str)> {
    let mut depth = 0i32;
    for (index, ch) in args.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => return Some((&args[..index], &args[index + 1..])),
            _ => (),
        }
    }
    None
}

fn module(device: &wgpu::Device, label: &str, sources: &[&str], gl_compat: bool) -> wgpu::ShaderModule {
    let common = common_source(gl_compat);
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(
            crate::cube_array::shader_source(
                format!("{common}\n{}", sources.join("\n")),
                gl_compat || crate::cube_array::fallback_required(),
            )
            .into(),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_device_scoped_and_released_with_the_last_owner() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("shader cache test requires a GPU adapter");
        let (device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (other_device, _) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let first = get(&device, false);
        let second = get(&device, false);
        assert!(Arc::ptr_eq(&first, &second));
        let other = get(&other_device, false);
        assert!(!Arc::ptr_eq(&first, &other), "modules cannot cross devices");
        let weak = Arc::downgrade(&first);
        drop(first);
        assert!(weak.upgrade().is_some(), "the second renderer still needs its modules");
        drop(second);
        assert!(weak.upgrade().is_none(), "the cache must not retain GPU resources");
        let reopened = get(&device, false);
        assert!(Arc::ptr_eq(&reopened, &get(&device, false)));
        assert!(Arc::ptr_eq(&other, &get(&other_device, false)));
    }

    #[test]
    fn gl_variant_avoids_raw_depth_loads_but_default_keeps_pcss_blocker_search() {
        let default = scene_source(false);
        let gl = scene_source(true);
        assert!(default.contains("textureLoad(shadow_map"));
        assert!(!gl.contains("textureLoad(shadow_map"));
        assert!(gl.contains("textureSampleCompareLevel(shadow_map"));
        assert!(default.contains("blocker_sum/blockers"));
        assert!(!gl.contains("blocker_sum/blockers"));
    }

    #[test]
    fn sky_derivatives_are_evaluated_before_non_uniform_branches() {
        let source = scene_source(false);
        let sky = source.split("fn fs_sky").nth(1).expect("sky fragment shader");
        let horizon = sky.find("let horizon_edge = max(fwidth(up)").expect("horizon derivative");
        let sun_edge = sky.find("let edge = max(fwidth(angle)").expect("sun derivative");
        let ground_branch = sky.find("if (frame.ground.w > 0.5").expect("ground branch");
        assert!(horizon < ground_branch, "fwidth must be outside direction-dependent control flow");
        assert!(sun_edge < ground_branch, "all sky derivatives must be outside direction-dependent control flow");
    }
}
