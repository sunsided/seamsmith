// Triplanar physically based material for the 3D preview: the texture, its normal map and
// its surface map projected along the model's three axes and blended by the normal, so no UV
// seam exists. Compiled after the toolkit's material prelude (`MaterialDesc::new`).
//
// The projections are fixed to the model, not the world, so the texture turns with it: the
// vertex stage hands the object-space position on in `data` and the object-space normal in
// `color` (the draw's tint is white, so the colour carries nothing else).
//
// Instance params: x metallic, y roughness and z occlusion strength, as for the toolkit's
// PBR material; w the tiles per two model units (one cube face). No subsurface scattering.

// Hand the object-space position and normal to the fragment stage.
@vertex
fn vs_main(in: MeshVertexIn) -> VsOut {
    var out = mesh_vertex(in);
    out.data = vec4<f32>(in.pos, 0.0);
    out.color = vec4<f32>(in.normal, 1.0);
    return out;
}

// One planar projection's tilted normal in world space, from the normal map sampled at
// `stored` and the projection coordinates `uv`, with the axes found from how the position
// and `uv` change over the screen (as the toolkit's `mesh_mapped_normal` does).
fn projected_normal(world: vec3<f32>, n: vec3<f32>, uv: vec2<f32>, stored: vec3<f32>) -> vec3<f32> {
    let tilt = stored * 2.0 - vec3<f32>(1.0);
    let dx = dpdx(world);
    let across = cross(dpdy(world), n);
    let along = cross(n, dx);
    let du = dpdx(uv);
    let dv = dpdy(uv);
    let side = sign(dot(dx, across));
    let tangent = (across * du.x + along * dv.x) * side;
    let bitangent = (across * du.y + along * dv.y) * side;
    let scale = inverseSqrt(max(max(dot(tangent, tangent), dot(bitangent, bitangent)), 1e-30));
    return (tangent * tilt.x - bitangent * tilt.y) * scale + n * tilt.z;
}

// Blend weights of the three projections from the object-space normal: sharp, so the zones
// where two projections mix (and ghost) stay narrow.
fn projection_weights(object_normal: vec3<f32>) -> vec3<f32> {
    let w = pow(abs(normalize(object_normal)), vec3<f32>(6.0));
    return w / max(w.x + w.y + w.z, 1e-6);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.data.xyz * (in.params.w * 0.5);
    let on = in.color.xyz;
    let w = projection_weights(on);
    let s = sign(on + vec3<f32>(1e-6));
    // Image coordinates per projection, u right and v down as seen from outside, so no face
    // shows the texture mirrored.
    let uv_x = vec2<f32>(-p.z * s.x, -p.y);
    let uv_y = vec2<f32>(p.x, p.z * s.y);
    let uv_z = vec2<f32>(p.x * s.z, -p.y);

    let base = textureSample(mesh_texture, mesh_sampler, uv_x) * w.x
        + textureSample(mesh_texture, mesh_sampler, uv_y) * w.y
        + textureSample(mesh_texture, mesh_sampler, uv_z) * w.z;
    let surface = textureSample(mesh_surface_map, mesh_surface_sampler, uv_x).rgb * w.x
        + textureSample(mesh_surface_map, mesh_surface_sampler, uv_y).rgb * w.y
        + textureSample(mesh_surface_map, mesh_surface_sampler, uv_z).rgb * w.z;

    let n = normalize(in.normal);
    let nx = projected_normal(in.world, n, uv_x, textureSample(mesh_normal_map, mesh_normal_sampler, uv_x).rgb);
    let ny = projected_normal(in.world, n, uv_y, textureSample(mesh_normal_map, mesh_normal_sampler, uv_y).rgb);
    let nz = projected_normal(in.world, n, uv_z, textureSample(mesh_normal_map, mesh_normal_sampler, uv_z).rgb);
    let mapped = normalize(nx * w.x + ny * w.y + nz * w.z);

    let occlusion = mix(1.0, surface.x, clamp(in.params.z, 0.0, 1.0));
    let lit = scene_pbr_subsurface(in.world, mapped, base.rgb, in.params.x * surface.z, in.params.y * surface.y, occlusion, 0.0);
    return vec4<f32>(scene_fog(in.world, lit), 1.0);
}
