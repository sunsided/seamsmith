//! Physically based material maps derived from a colour texture, for the 3D preview and
//! export: height (from luminance), a tangent-space normal map (bump) and an ORM surface map
//! (occlusion, roughness, metallic, as glTF packs them).
//!
//! Every filter wraps around the edges, so the maps of a tileable texture tile too.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::image::{Image, to_f32, to_isize};

/// How the maps are derived.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, novafile::NovaSchema)]
#[serde(default)]
pub struct MaterialSettings {
    /// Treat dark as high instead of bright.
    #[nova(default = "false")]
    pub invert_height: bool,
    /// Bump strength of the normal map; 0 is flat.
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
    /// How dark the lowest areas get in the occlusion channel, `0..=1`.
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
            bump: 3.0,
            roughness_bright: 0.35,
            roughness_dark: 0.9,
            metallic: 0.0,
            occlusion: 0.6,
            displacement: 0.0,
        }
    }
}

/// The derived maps; all are data (linear values), the same size as the texture.
#[derive(Clone, Debug)]
pub struct Maps {
    /// Height in every colour channel, `0..=1` from the robust minimum to maximum.
    pub height: Image,
    /// Tangent-space normals, `n * 0.5 + 0.5`; green points up the image (glTF, Blender).
    pub normal: Image,
    /// Red occlusion, green roughness, blue metallic.
    pub orm: Image,
}

/// Fraction of texels clipped at each end when normalising the height.
const CLIP: f32 = 0.005;

/// Derive all maps of `img`.
#[must_use]
pub fn derive(img: &Image, settings: &MaterialSettings) -> Maps {
    let luminance = luminance(img);
    let lightness = normalise(&luminance);
    let height: Vec<f32> = if settings.invert_height {
        lightness.iter().map(|h| 1.0 - h).collect()
    } else {
        lightness.clone()
    };

    let (w, h) = (img.width(), img.height());
    Maps {
        height: Image::from_fn(w, h, |x, y| {
            let v = height[y * w + x];
            [v, v, v, 1.0]
        }),
        normal: normals(&height, w, h, settings.bump),
        orm: Image::from_fn(w, h, |x, y| {
            orm(height[y * w + x], lightness[y * w + x], settings)
        }),
    }
}

/// One ORM texel from the height and (uninverted) lightness of its texel.
fn orm(height: f32, lightness: f32, settings: &MaterialSettings) -> [f32; 4] {
    let occlusion = 1.0 - settings.occlusion.clamp(0.0, 1.0) * (1.0 - height);
    let roughness =
        settings.roughness_dark + (settings.roughness_bright - settings.roughness_dark) * lightness;
    [
        occlusion,
        roughness.clamp(0.0, 1.0),
        settings.metallic.clamp(0.0, 1.0),
        1.0,
    ]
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

/// Tangent-space normals of a `w × h` height field via wrapped Sobel gradients.
///
/// The slope is scaled by the texture's size over 256 so a bump strength looks the same at
/// every resolution.
fn normals(height: &[f32], w: usize, h: usize, bump: f32) -> Image {
    let at = |x: isize, y: isize| {
        let (x, y) = (
            crate::image::wrap_index(x, w),
            crate::image::wrap_index(y, h),
        );
        height[y * w + x]
    };
    let scale = bump * to_f32(w.max(h)) / 256.0 / 8.0;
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
        let maps = derive(&Image::new(8, 8, [0.3; 4]), &MaterialSettings::default());
        for p in maps.normal.pixels() {
            assert!((p[0] - 0.5).abs() < 1e-6 && (p[1] - 0.5).abs() < 1e-6 && p[2] > 0.99);
        }
    }

    /// Height rising towards the bottom tilts the normal up the image: green above 0.5.
    #[test]
    fn green_points_up() {
        let maps = derive(&ramp_down(32), &MaterialSettings::default());
        let p = maps.normal.get(10, 16);
        assert!(p[1] > 0.501, "green {}", p[1]);
        assert!((p[0] - 0.5).abs() < 1e-4, "red {}", p[0]);
    }

    /// A bump at the left edge tilts normals at the right edge: gradients wrap.
    #[test]
    fn gradients_wrap() {
        let mut img = Image::new(16, 16, [0.0; 4]);
        img.set(0, 8, [1.0; 4]);
        let maps = derive(&img, &MaterialSettings::default());
        assert!(
            maps.normal.get(15, 8)[0] < 0.49,
            "wrapped neighbour leans away"
        );
    }

    /// Bright texels get the bright roughness.
    #[test]
    fn roughness_follows_lightness() {
        let settings = MaterialSettings::default();
        let maps = derive(&ramp_down(64), &settings);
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
}
