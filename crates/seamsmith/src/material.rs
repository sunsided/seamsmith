//! Physically based material maps of a texture, for the 3D preview and export: height, a
//! tangent-space normal map (bump) and an ORM surface map (occlusion, roughness, metallic, as
//! glTF packs them).
//!
//! Maps the texture ships with are used as they are, adjusted by the settings where that
//! makes sense (bump strength, inverted height, occlusion strength); the others are derived:
//! height from luminance, normals and occlusion from the height, roughness from lightness.
//!
//! Every filter wraps around the edges, so the maps of a tileable texture tile too.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::image::{Image, to_f32, to_isize};
use crate::texture::{Channel, Texture};

/// How the maps are derived.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct MaterialSettings {
    /// Treat dark as high instead of bright.
    #[nova(default = "false")]
    pub invert_height: bool,
    /// Bump strength of the normal map; 0 is flat. A shipped normal map is shown at its own
    /// strength at the default, [`DEFAULT_BUMP`].
    #[nova(default = "3.0")]
    pub bump: f32,
    /// Roughness of the brightest texels, `0..=1`.
    #[nova(default = "0.35")]
    pub roughness_bright: f32,
    /// Roughness of the darkest texels, `0..=1`.
    #[nova(default = "0.9")]
    pub roughness_dark: f32,
    /// Metallic value everywhere, `0..=1`.
    #[nova(default = "0.0")]
    pub metallic: f32,
    /// How dark texels hemmed in by higher ones get in the occlusion channel, `0..=1`.
    #[nova(default = "0.6")]
    pub occlusion: f32,
    /// Vertex displacement of the 3D preview, as a fraction of the model's size.
    #[nova(default = "0.0")]
    pub displacement: f32,
}

impl Default for MaterialSettings {
    fn default() -> Self {
        Self {
            invert_height: false,
            bump: DEFAULT_BUMP,
            roughness_bright: 0.35,
            roughness_dark: 0.9,
            metallic: 0.0,
            occlusion: 0.6,
            displacement: 0.0,
        }
    }
}

/// The bump strength at which a shipped normal map keeps its own strength.
pub const DEFAULT_BUMP: f32 = 3.0;

/// The maps; all are data (linear values), the same size as the texture.
#[derive(Clone, Debug)]
pub struct Maps {
    /// Height in every colour channel, `0..=1` from the robust minimum to maximum.
    pub height: Image,
    /// Tangent-space normals, `n * 0.5 + 0.5`; green points up the image (glTF, Blender).
    pub normal: Image,
    /// Red occlusion, green roughness, blue metallic.
    pub orm: Image,
    /// The channels taken from the texture's own maps rather than derived.
    pub shipped: Vec<Channel>,
}

/// Fraction of texels clipped at each end when normalising the height.
const CLIP: f32 = 0.005;

/// All maps of `texture`: its own where it has them, derived from its colour otherwise.
#[must_use]
pub fn derive(texture: &Texture, settings: &MaterialSettings) -> Maps {
    let img = &texture.color;
    let (w, h) = (img.width(), img.height());
    let lightness = normalise(&luminance(img));
    let raw_height = match texture.maps.get(&Channel::Height) {
        Some(map) => map.pixels().iter().map(|p| p[0]).collect(),
        None => lightness.clone(),
    };
    let height: Vec<f32> = if settings.invert_height {
        raw_height.iter().map(|h| 1.0 - h).collect()
    } else {
        raw_height
    };

    let normal = match texture.maps.get(&Channel::Normal) {
        Some(map) => scale_normals(map, settings.bump / DEFAULT_BUMP),
        None => normals(&height, w, h, settings.bump),
    };
    let openness = match texture.maps.get(&Channel::Occlusion) {
        Some(map) => map.pixels().iter().map(|p| p[0]).collect(),
        None => sky_visibility(&height, w, h, settings.bump),
    };
    let surface = Surface {
        roughness: texture.maps.get(&Channel::Roughness),
        metallic: texture.maps.get(&Channel::Metallic),
    };

    Maps {
        height: Image::from_fn(w, h, |x, y| {
            let v = height[y * w + x];
            [v, v, v, 1.0]
        }),
        normal,
        orm: Image::from_fn(w, h, |x, y| {
            let k = y * w + x;
            surface.texel(x, y, openness[k], lightness[k], settings)
        }),
        shipped: Channel::ALL
            .into_iter()
            .filter(|c| texture.maps.contains_key(c))
            .collect(),
    }
}

/// The shipped roughness and metalness of a texture, each `None` where it has none.
struct Surface<'a> {
    /// Roughness.
    roughness: Option<&'a Image>,
    /// Metalness.
    metallic: Option<&'a Image>,
}

impl Surface<'_> {
    /// One ORM texel at `(x, y)`: the ambient `openness` (0 enclosed, 1 open) scaled by its
    /// strength; the others shipped where there are maps, else derived from the (uninverted)
    /// `lightness`.
    fn texel(
        &self,
        x: usize,
        y: usize,
        openness: f32,
        lightness: f32,
        settings: &MaterialSettings,
    ) -> [f32; 4] {
        let occlusion = 1.0 - settings.occlusion.clamp(0.0, 1.0) * (1.0 - openness);
        let roughness = self.roughness.map_or_else(
            || {
                settings.roughness_dark
                    + (settings.roughness_bright - settings.roughness_dark) * lightness
            },
            |m| m.get(x, y)[0],
        );
        let metallic = self.metallic.map_or(settings.metallic, |m| m.get(x, y)[0]);
        [
            occlusion,
            roughness.clamp(0.0, 1.0),
            metallic.clamp(0.0, 1.0),
            1.0,
        ]
    }
}

/// A normal map with its tilt scaled by `strength`: 1 keeps it, 0 flattens it.
fn scale_normals(map: &Image, strength: f32) -> Image {
    Image::from_fn(map.width(), map.height(), |x, y| {
        let p = map.get(x, y);
        let n = [
            (p[0] * 2.0 - 1.0) * strength,
            (p[1] * 2.0 - 1.0) * strength,
            (p[2] * 2.0 - 1.0).max(1e-3),
        ];
        let len = n.iter().map(|v| v * v).sum::<f32>().sqrt();
        [
            n[0] / len * 0.5 + 0.5,
            n[1] / len * 0.5 + 0.5,
            n[2] / len * 0.5 + 0.5,
            1.0,
        ]
    })
}

/// Rec. 709 luminance of each texel, row-major.
fn luminance(img: &Image) -> Vec<f32> {
    img.pixels()
        .iter()
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .collect()
}

/// `values` mapped linearly so the [`CLIP`] quantiles land on 0 and 1, clamped.
fn normalise(values: &[f32]) -> Vec<f32> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "fraction of a length"
    )]
    let at = |q: f32| sorted[((to_f32(sorted.len() - 1) * q) as usize).min(sorted.len() - 1)];
    let (lo, hi) = (at(CLIP), at(1.0 - CLIP));
    let span = (hi - lo).max(1e-6);
    values
        .iter()
        .map(|v| ((v - lo) / span).clamp(0.0, 1.0))
        .collect()
}

/// How many texels a height of 1 stands above a height of 0 at `bump` strength.
///
/// Proportional to the texture's size, so a bump strength looks the same at every resolution.
fn relief_texels(w: usize, h: usize, bump: f32) -> f32 {
    bump * to_f32(w.max(h)) / 256.0
}

/// How much deeper than [`normals`] the relief is for occlusion. The default bump is shallower
/// than real surfaces; 4 to 8 matched the shipped occlusion of the 30 example materials best.
const OCCLUSION_RELIEF: f32 = 6.0;

/// Fraction of the sky each texel of a `w × h` height field sees, `0..=1`, with wrapping: 1 on
/// open ground however low it lies, less in crevices and at the foot of raised parts.
///
/// Follows `bump` like [`normals`], [`OCCLUSION_RELIEF`] times as deep. The horizon is probed in eight
/// directions; each lets through the cosine-weighted share of sky above it.
fn sky_visibility(height: &[f32], w: usize, h: usize, bump: f32) -> Vec<f32> {
    let relief = relief_texels(w, h, bump) * OCCLUSION_RELIEF;
    let probes = horizon_probes(w, h, relief);
    let visible = |x: usize, y: usize| {
        let here = height[y * w + x];
        let sum: f32 = probes
            .iter()
            .map(|direction| {
                let slope = direction.iter().fold(0.0f32, |steepest, probe| {
                    let there = height[(y + probe.dy) % h * w + (x + probe.dx) % w];
                    steepest.max((there - here) * probe.slope)
                });
                1.0 / (1.0 + slope * slope)
            })
            .sum();
        sum / to_f32(probes.len())
    };

    (0..w * h)
        .into_par_iter()
        .map(|i| visible(i % w, i / w))
        .collect()
}

/// A place to look for the horizon, relative to a texel.
#[derive(Clone, Copy)]
struct Probe {
    /// Columns to the right, wrapped into `0..w`.
    dx: usize,
    /// Rows down, wrapped into `0..h`.
    dy: usize,
    /// Slope towards the probe per unit of height difference.
    slope: f32,
}

/// Probe distances as divisors of the texture's longer side.
const PROBE_DIVISORS: [usize; 5] = [512, 256, 128, 64, 32];

/// The probes of [`sky_visibility`], grouped by direction, for a relief `relief` texels high.
fn horizon_probes(w: usize, h: usize, relief: f32) -> [[Probe; PROBE_DIVISORS.len()]; 8] {
    const DIRECTIONS: [(isize, isize); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    DIRECTIONS.map(|(x, y)| {
        PROBE_DIVISORS.map(|divisor| {
            let reach = (w.max(h) / divisor).max(1);
            // Diagonal steps are √2 longer; 181/256 ≈ 1/√2.
            let steps = if x != 0 && y != 0 {
                (reach * 181 / 256).max(1)
            } else {
                reach
            };
            let (dx, dy) = (x * to_isize(steps), y * to_isize(steps));
            let distance = to_f32(steps) * to_f32(x.unsigned_abs() + y.unsigned_abs()).sqrt();

            Probe {
                dx: crate::image::wrap_index(dx, w),
                dy: crate::image::wrap_index(dy, h),
                slope: relief / distance,
            }
        })
    })
}

/// Tangent-space normals of a `w × h` height field via wrapped Sobel gradients.
fn normals(height: &[f32], w: usize, h: usize, bump: f32) -> Image {
    let at = |x: isize, y: isize| {
        let (x, y) = (
            crate::image::wrap_index(x, w),
            crate::image::wrap_index(y, h),
        );
        height[y * w + x]
    };
    // The Sobel weights sum to 8 per texel of distance.
    let scale = relief_texels(w, h, bump) / 8.0;
    let mut out = Image::new(w, h, [0.5, 0.5, 1.0, 1.0]);

    out.pixels_mut()
        .par_chunks_mut(w)
        .enumerate()
        .for_each(|(y, row)| {
            let y = to_isize(y);
            for (x, texel) in row.iter_mut().enumerate() {
                let x = to_isize(x);
                let dx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1))
                    - (at(x - 1, y - 1) + 2.0 * at(x - 1, y) + at(x - 1, y + 1));
                // Rows grow downwards; positive `dy` means the surface rises towards the bottom.
                let dy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1))
                    - (at(x - 1, y - 1) + 2.0 * at(x, y - 1) + at(x + 1, y - 1));
                *texel = encode_normal(-dx * scale, dy * scale);
            }
        });

    out
}

/// The unit normal `(nx, ny, 1)` normalised and packed into `0..=1`.
fn encode_normal(nx: f32, ny: f32) -> [f32; 4] {
    let len = (nx * nx + ny * ny + 1.0).sqrt();
    [
        nx / len * 0.5 + 0.5,
        ny / len * 0.5 + 0.5,
        1.0 / len * 0.5 + 0.5,
        1.0,
    ]
}

#[cfg(test)]
mod tests {
    //! Map conventions: flat, wrapped, green up.

    use super::*;

    /// A grey ramp down the image, `v` growing with `y`.
    fn ramp_down(size: usize) -> Image {
        Image::from_fn(size, size, |_, y| {
            let v = to_f32(y) / to_f32(size);
            [v, v, v, 1.0]
        })
    }

    /// A flat image has flat normals.
    #[test]
    fn flat_is_flat() {
        let maps = derive(
            &Texture::new(Image::new(8, 8, [0.3; 4])),
            &MaterialSettings::default(),
        );
        for p in maps.normal.pixels() {
            assert!((p[0] - 0.5).abs() < 1e-6 && (p[1] - 0.5).abs() < 1e-6 && p[2] > 0.99);
        }
    }

    /// Height rising towards the bottom tilts the normal up the image: green above 0.5.
    #[test]
    fn green_points_up() {
        let maps = derive(&Texture::new(ramp_down(32)), &MaterialSettings::default());
        let p = maps.normal.get(10, 16);
        assert!(p[1] > 0.501, "green {}", p[1]);
        assert!((p[0] - 0.5).abs() < 1e-4, "red {}", p[0]);
    }

    /// A bump at the left edge tilts normals at the right edge: gradients wrap.
    #[test]
    fn gradients_wrap() {
        let mut img = Image::new(16, 16, [0.0; 4]);
        img.set(0, 8, [1.0; 4]);
        let maps = derive(&Texture::new(img.clone()), &MaterialSettings::default());
        assert!(
            maps.normal.get(15, 8)[0] < 0.49,
            "wrapped neighbour leans away"
        );
    }

    /// Bright texels get the bright roughness.
    #[test]
    fn roughness_follows_lightness() {
        let settings = MaterialSettings::default();
        let maps = derive(&Texture::new(ramp_down(64)), &settings);
        let (top, bottom) = (maps.orm.get(0, 0)[1], maps.orm.get(0, 63)[1]);
        assert!(
            (top - settings.roughness_dark).abs() < 0.02,
            "dark top {top}"
        );
        assert!(
            (bottom - settings.roughness_bright).abs() < 0.02,
            "bright bottom {bottom}"
        );
    }

    /// Low ground is open where it is wide, and occluded in a pit and next to a wall, also
    /// across the wrap.
    #[test]
    fn occlusion_needs_something_higher_nearby() {
        let size = 128;
        let mut height = vec![0.0; size * size];
        for row in height.chunks_mut(size) {
            row[64..].fill(1.0);
        }
        height[64 * size + 96] = 0.0;

        let open = sky_visibility(&height, size, size, DEFAULT_BUMP);
        let at = |x: usize| open[64 * size + x];
        assert!((at(32) - 1.0).abs() < 1e-6, "wide low ground {}", at(32));
        assert!((at(80) - 1.0).abs() < 1e-6, "high ground {}", at(80));
        assert!(at(96) < 0.6, "pit {}", at(96));
        assert!(at(63) < 0.8, "foot of the wall {}", at(63));
        assert!((at(0) - at(63)).abs() < 1e-6, "wrapped wall {}", at(0));
    }

    /// Shipped maps win over derived ones: roughness and normals as stored at the default
    /// bump, occlusion scaled by its strength, and they are reported as shipped.
    #[test]
    fn shipped_maps_are_used() {
        let mut texture = Texture::new(ramp_down(16));
        let tilted = [0.7, 0.4, 0.9, 1.0];
        texture
            .maps
            .insert(Channel::Normal, Image::new(16, 16, tilted));
        texture
            .maps
            .insert(Channel::Roughness, Image::new(16, 16, [0.25; 4]));
        texture
            .maps
            .insert(Channel::Occlusion, Image::new(16, 16, [0.5; 4]));
        let settings = MaterialSettings::default();
        let maps = derive(&texture, &settings);

        let [ao, roughness, metallic, _] = maps.orm.get(3, 3);
        assert!((roughness - 0.25).abs() < 1e-6);
        assert!((ao - (1.0 - settings.occlusion * 0.5)).abs() < 1e-6);
        assert!(metallic.abs() < 1e-6);

        let expected = crate::texture::renormalize_normals(&Image::new(1, 1, tilted)).get(0, 0);
        let n = maps.normal.get(3, 3);
        assert!(
            (0..3).all(|c| (n[c] - expected[c]).abs() < 1e-5),
            "{n:?} vs {expected:?}"
        );
        assert_eq!(
            maps.shipped,
            vec![Channel::Normal, Channel::Roughness, Channel::Occlusion]
        );
    }
}
