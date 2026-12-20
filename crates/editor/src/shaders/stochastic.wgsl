// Histogram-preserving stochastic tiling (Heitz & Neyret 2018, Deliot & Heitz 2019).
//
// Each pixel blends three samples of the Gaussianised texture, taken at random offsets chosen
// per vertex of a triangle grid, with variance-preserving weights, then maps the blend back
// to colour through the inverse lookup table. `mode == 0` samples the plain texture instead,
// for comparison.
//
// Bindings: 0 params, 1 Gaussianised texture (linear data), 2 LUT (sRGB colour), 3 plain
// texture (sRGB colour), 4 repeat sampler, 5 clamp sampler.

struct Params {
    // Target rectangle in framebuffer pixels: min.xy, size.xy.
    rect: vec4<f32>,
    // Texture repetitions across the rectangle's height.
    scale: f32,
    // 0 = plain repeat, 1 = stochastic.
    mode: u32,
    // 1 when the target is not sRGB and the shader must encode.
    encode_srgb: u32,
    // Sharpness of the blend weights; 1 is the plain barycentric blend.
    contrast: f32,
    // UV pan in texture repetitions.
    pan: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var gaussian: texture_2d<f32>;
@group(0) @binding(2) var lut: texture_2d<f32>;
@group(0) @binding(3) var plain: texture_2d<f32>;
@group(0) @binding(4) var repeat_sampler: sampler;
@group(0) @binding(5) var clamp_sampler: sampler;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    // One triangle covering the screen; the scissor rect limits it to the preview.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

// Pseudo-random offset of a triangle-grid vertex.
fn hash(p: vec2<f32>) -> vec2<f32> {
    let q = vec2<f32>(dot(p, vec2<f32>(127.1, 311.7)), dot(p, vec2<f32>(269.5, 183.3)));
    return fract(sin(q) * 43758.5453);
}

struct Grid {
    weights: vec3<f32>,
    v1: vec2<f32>,
    v2: vec2<f32>,
    v3: vec2<f32>,
};

// The triangle of a skewed grid containing `uv`, with barycentric weights.
fn triangle_grid(uv_in: vec2<f32>) -> Grid {
    let uv = uv_in * 3.464; // 2 * sqrt(3): about one texture per triangle
    let skewed = vec2<f32>(uv.x, -0.57735027 * uv.x + 1.15470054 * uv.y);
    let base = floor(skewed);
    let f = fract(skewed);
    let z = 1.0 - f.x - f.y;
    var g: Grid;
    if z > 0.0 {
        g.weights = vec3<f32>(z, f.y, f.x);
        g.v1 = base;
        g.v2 = base + vec2<f32>(0.0, 1.0);
        g.v3 = base + vec2<f32>(1.0, 0.0);
    } else {
        g.weights = vec3<f32>(-z, 1.0 - f.y, 1.0 - f.x);
        g.v1 = base + vec2<f32>(1.0, 1.0);
        g.v2 = base + vec2<f32>(1.0, 0.0);
        g.v3 = base + vec2<f32>(0.0, 1.0);
    }
    return g;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn lut_lookup(g: vec3<f32>) -> vec3<f32> {
    let r = textureSampleLevel(lut, clamp_sampler, vec2<f32>(g.r, 0.5), 0.0).r;
    let gg = textureSampleLevel(lut, clamp_sampler, vec2<f32>(g.g, 0.5), 0.0).g;
    let b = textureSampleLevel(lut, clamp_sampler, vec2<f32>(g.b, 0.5), 0.0).b;
    return vec3<f32>(r, gg, b);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = (pos.xy - params.rect.xy) / params.rect.w * params.scale + params.pan;
    let dx = dpdx(uv);
    let dy = dpdy(uv);

    var colour: vec3<f32>;
    if params.mode == 0u {
        colour = textureSampleGrad(plain, repeat_sampler, uv, dx, dy).rgb;
    } else {
        let grid = triangle_grid(uv);
        var w = pow(grid.weights, vec3<f32>(params.contrast));
        w = w / (w.x + w.y + w.z);
        let g1 = textureSampleGrad(gaussian, repeat_sampler, uv + hash(grid.v1), dx, dy).rgb;
        let g2 = textureSampleGrad(gaussian, repeat_sampler, uv + hash(grid.v2), dx, dy).rgb;
        let g3 = textureSampleGrad(gaussian, repeat_sampler, uv + hash(grid.v3), dx, dy).rgb;
        let blended = (w.x * g1 + w.y * g2 + w.z * g3 - 0.5) * inverseSqrt(dot(w, w)) + 0.5;
        colour = lut_lookup(clamp(blended, vec3<f32>(0.0), vec3<f32>(1.0)));
    }

    if params.encode_srgb == 1u {
        colour = to_srgb(colour);
    }
    return vec4<f32>(colour, 1.0);
}
