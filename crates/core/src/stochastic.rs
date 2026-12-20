//! Precomputation for histogram-preserving stochastic tiling (Heitz & Neyret 2018).
//!
//! The shader blends three randomly offset samples per pixel. Blending uncorrelated samples
//! changes the histogram, so the texture is first *Gaussianised*: every channel is remapped by
//! rank to a normal distribution (mean ½, std ⅙), where variance-preserving blending keeps the
//! distribution exactly. A lookup table then maps blended values back to the original colours.
//!
//! Shortcut: channels are Gaussianised independently, without the paper's PCA decorrelation;
//! strongly coloured textures can shift hue slightly. Add PCA when that shows.

use crate::image::{Image, Rgba, to_f32};

/// Entries of the inverse lookup table.
pub const LUT_SIZE: usize = 1024;

/// Standard deviation of the Gaussianised channels; ±3σ spans `0..=1`.
pub const SIGMA: f32 = 1.0 / 6.0;

/// The two textures the stochastic shader samples.
#[derive(Clone, Debug)]
pub struct Prepared {
    /// The Gaussianised texture: same size as the input, values are distribution positions in
    /// `0..=1`, not colours. Sample it linearly, without sRGB decoding.
    pub gaussian: Image,
    /// [`LUT_SIZE`] × 1 inverse table: entry `k` holds the linear colour at Gaussian value
    /// `(k + 0.5) / LUT_SIZE`.
    pub lut: Image,
}

/// Gaussianise `img` and build its inverse lookup table.
#[must_use]
pub fn prepare(img: &Image) -> Prepared {
    let n = img.pixels().len();
    let mut gaussian = img.clone();
    let mut lut = Image::new(LUT_SIZE, 1, [0.0; 4]);

    for c in 0..4 {
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| img.pixels()[a][c].total_cmp(&img.pixels()[b][c]));
        for (rank, &idx) in order.iter().enumerate() {
            let u = (to_f32(rank) + 0.5) / to_f32(n);
            gaussian.pixels_mut()[idx][c] = (0.5 + SIGMA * inverse_normal_cdf(u)).clamp(0.0, 1.0);
        }

        for k in 0..LUT_SIZE {
            let g = (to_f32(k) + 0.5) / to_f32(LUT_SIZE);
            let u = normal_cdf((g - 0.5) / SIGMA);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "u in 0..1"
            )]
            let rank = ((u * to_f32(n)) as usize).min(n - 1);
            lut.pixels_mut()[k][c] = img.pixels()[order[rank]][c];
        }
    }

    Prepared { gaussian, lut }
}

/// The colour the LUT gives Gaussian values `g`, linearly interpolated as the GPU would.
#[must_use]
pub fn lookup(lut: &Image, g: Rgba) -> Rgba {
    std::array::from_fn(|c| {
        let x = (g[c] * to_f32(LUT_SIZE) - 0.5).clamp(0.0, to_f32(LUT_SIZE - 1));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "clamped to the table"
        )]
        let i = x.floor() as usize;
        let t = x - x.floor();
        let next = (i + 1).min(LUT_SIZE - 1);
        lut.get(i, 0)[c] * (1.0 - t) + lut.get(next, 0)[c] * t
    })
}

/// Standard normal CDF via Abramowitz & Stegun 7.1.26 (error below 1.5e-7).
fn normal_cdf(z: f32) -> f32 {
    let x = f64::from(z) / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let erf = 1.0 - poly * (-x * x).exp();
    let erf = if x < 0.0 { -erf } else { erf };
    #[expect(clippy::cast_possible_truncation, reason = "a probability fits f32")]
    let p = f64::midpoint(1.0, erf) as f32;
    p
}

/// Inverse standard normal CDF (Acklam's rational approximation, relative error ~1e-9).
fn inverse_normal_cdf(p: f32) -> f32 {
    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838,
        -2.549_732_539_343_734,
        4.374_664_141_464_968,
        2.938_163_982_698_783,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996,
        3.754_408_661_907_416,
    ];
    const LOW: f64 = 0.024_25;

    let p = f64::from(p).clamp(1e-12, 1.0 - 1e-12);
    let tail = |q: f64| {
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };
    let z = if p < LOW {
        tail((-2.0 * p.ln()).sqrt())
    } else if p > 1.0 - LOW {
        -tail((-2.0 * (1.0 - p).ln()).sqrt())
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    };

    #[expect(clippy::cast_possible_truncation, reason = "a z-score fits f32")]
    let z = z as f32;
    z
}

#[cfg(test)]
mod tests {
    //! Gaussianisation is invertible through the table.

    use super::*;
    use crate::testing::photo_like;

    /// The CDF and its inverse agree.
    #[test]
    fn cdf_inverse() {
        for z in [-2.5f32, -1.0, 0.0, 0.3, 2.0] {
            assert!(
                (inverse_normal_cdf(normal_cdf(z)) - z).abs() < 1e-3,
                "z {z}"
            );
        }
    }

    /// Gaussianise then look up: 99 % of samples within 1/255. The rest sit in the tails beyond
    /// ±3σ, which the `0..=1` range clamps, and come back merely close.
    #[test]
    fn round_trip() {
        let img = photo_like(64, 64, 10);
        let prepared = prepare(&img);
        let mut errors: Vec<f32> = img
            .pixels()
            .iter()
            .zip(prepared.gaussian.pixels())
            .flat_map(|(&p, &g)| {
                let back = lookup(&prepared.lut, g);
                (0..3).map(move |c| (back[c] - p[c]).abs())
            })
            .collect();
        errors.sort_by(f32::total_cmp);
        let p99 = errors[errors.len() * 99 / 100];
        assert!(p99 < 1.0 / 255.0, "p99 {p99}");
        assert!(
            errors[errors.len() - 1] < 0.15,
            "max {}",
            errors[errors.len() - 1]
        );
    }
}
