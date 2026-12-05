// The tools' overlay: guide lines and round handles, drawn into the finished picture
// against the scene's depth, then faintly through it. Prefixed with common.wgsl.

struct Fade {
    alpha: vec4<f32>,
};
@group(1) @binding(0) var<uniform> fade: Fade;

struct LineIn {
    @location(0) start: vec3<f32>,
    @location(1) end: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) width: f32,
};

struct PointIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) corner: vec2<f32>,
    @location(2) world: vec3<f32>,
};

// The overlay is drawn after the temporal filter with the unjittered projection, against
// a depth drawn jittered by up to half a pixel: on a surface it lies on (the axes on a
// floor at z = 0) the two would fight, dashing the line. Half a percent of the distance
// towards the camera (reverse-Z depth scales with 1 / distance) covers half a pixel on
// surfaces up to about 85 degrees from facing the camera.
fn overlay_clip(position: vec3<f32>) -> vec4<f32> {
    let clip = frame.view_proj_unjittered * vec4<f32>(position, 1.0);
    // Reverse-Z places the near plane at z = w. Perspective depth is reciprocal,
    // while orthographic depth is linear; use a half-pixel world offset for the
    // latter and keep either bias inside the clip volume.
    let perspective_z = clip.z * 1.005;
    let depth_per_world = -(
        frame.view_proj_unjittered[0].z * frame.forward.x
        + frame.view_proj_unjittered[1].z * frame.forward.y
        + frame.view_proj_unjittered[2].z * frame.forward.z);
    let orthographic_bias = max(depth_per_world, 0.0)
        * max(frame.matcap.y, 0.0) / max(frame.viewport.y, 1.0) * 0.5;
    let orthographic_z = clip.z + orthographic_bias * clip.w;
    let wanted_z = select(perspective_z, orthographic_z, frame.matcap.w > 0.5);
    let inside_near_plane = wanted_z < clip.w * (1.0 - 1e-6);
    let biased_z = select(clip.z, wanted_z, inside_near_plane);
    return vec4<f32>(clip.xy, biased_z, clip.w);
}

@vertex
fn vs_line(v: LineIn, @builtin(vertex_index) index: u32) -> LineOut {
    let corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0));
    let corner = corners[index];
    let start = overlay_clip(v.start);
    let end = overlay_clip(v.end);
    let start_ndc = start.xy / max(start.w, 1e-6);
    let end_ndc = end.xy / max(end.w, 1e-6);
    let pixels = (end_ndc - start_ndc) * frame.viewport.xy;
    let direction = pixels / max(length(pixels), 1e-4);
    let normal = vec2<f32>(-direction.y, direction.x);
    var clip = mix(start, end, corner.x);
    clip = vec4<f32>(clip.xy + normal * corner.y * v.width * frame.viewport.zw * clip.w, clip.zw);
    var out: LineOut;
    out.clip = clip;
    out.color = v.color;
    out.world = mix(v.start, v.end, corner.x);
    out.corner = corner;
    return out;
}

@fragment
fn fs_line(in: LineOut) -> @location(0) vec4<f32> {
    if (section_clipped(in.world)) { discard; }
    return vec4<f32>(in.color.rgb, in.color.a * fade.alpha.x);
}

// One instance per handle, six vertices making a screen-aligned square.
@vertex
fn vs_point(v: PointIn, @builtin(vertex_index) index: u32) -> LineOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0));
    let corner = corners[index];
    var out: LineOut;
    let center = overlay_clip(v.position);
    let half_size = frame.params1.z * 0.5;
    out.clip = center + vec4<f32>(corner * half_size * 2.0 * frame.viewport.zw * center.w, 0.0, 0.0);
    out.color = v.color;
    out.world = v.position;
    out.corner = corner;
    return out;
}

@fragment
fn fs_point(in: LineOut) -> @location(0) vec4<f32> {
    if (section_clipped(in.world)) { discard; }
    let radius = length(in.corner);
    if (radius > 1.0) {
        discard;
    }
    let edge = smoothstep(1.0, 1.0 - fwidth(radius) * 1.5, radius);
    return vec4<f32>(in.color.rgb, in.color.a * fade.alpha.x * edge);
}
