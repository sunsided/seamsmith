//! Writing results: a plain PNG, or the bundle a game needs for stochastic sampling.

use std::path::Path;

use anyhow::{Context as _, Result};
use seamsmith_core::Image;
use seamsmith_core::stochastic::{LUT_SIZE, Prepared, SIGMA};
use serde::Serialize;

use crate::stochastic_view::WGSL;

/// Description of a stochastic bundle, written as `stochastic.nova` next to its textures.
#[derive(Serialize, novafile::NovaSchema)]
#[nova(name = "seamsmith-stochastic", version = "1.0.0")]
struct Manifest {
    /// The tileable texture itself, sRGB, for plain repeat sampling.
    texture: String,
    /// The Gaussianised texture: linear data (not colour), sample without sRGB decoding.
    gaussian: String,
    /// The inverse lookup table, `lut_size × 1`, sRGB colour.
    lut: String,
    /// The reference shader (WGSL).
    shader: String,
    /// Entries of the lookup table.
    lut_size: u32,
    /// Standard deviation of the Gaussianised channels.
    sigma: f32,
}

/// Save `img` as a PNG at `path`, 16 bits per channel when `sixteen_bit`.
///
/// # Errors
///
/// Fails if encoding or writing fails.
pub fn png(img: &Image, path: &Path, sixteen_bit: bool) -> Result<()> {
    img.save_png(path, sixteen_bit)
        .with_context(|| format!("writing {}", path.display()))
}

/// Write the stochastic bundle into `dir`: texture, Gaussianised texture, LUT, shader and
/// manifest, all prefixed with `stem`.
///
/// # Errors
///
/// Fails if any file cannot be written.
pub fn bundle(dir: &Path, stem: &str, img: &Image, prepared: &Prepared) -> Result<()> {
    let name = |suffix: &str| format!("{stem}{suffix}");
    let manifest = Manifest {
        texture: name(".png"),
        gaussian: name(".gaussian.png"),
        lut: name(".lut.png"),
        shader: "stochastic.wgsl".into(),
        lut_size: u32::try_from(LUT_SIZE).expect("small constant"),
        sigma: SIGMA,
    };

    png(img, &dir.join(&manifest.texture), true)?;
    let gaussian = dir.join(&manifest.gaussian);
    prepared
        .gaussian
        .save_png_data(&gaussian)
        .with_context(|| format!("writing {}", gaussian.display()))?;
    png(&prepared.lut, &dir.join(&manifest.lut), true)?;
    write(&dir.join(&manifest.shader), WGSL)?;

    let text = novafile::serde::to_string(&manifest).map_err(|e| anyhow::anyhow!("{e}"))?;
    write(
        &dir.join(name(".stochastic.nova")),
        &format!("# seamsmith stochastic texture bundle\n{text}"),
    )
}

/// Write `text` to `path`.
fn write(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
}

/// Write the derived material maps into `dir` as 16-bit data PNGs: `<stem>.height.png`,
/// `<stem>.normal.png` (green up) and `<stem>.orm.png` (occlusion, roughness, metallic).
///
/// # Errors
///
/// Fails if any file cannot be written.
pub fn material_maps(dir: &Path, stem: &str, maps: &seamsmith_core::material::Maps) -> Result<()> {
    for (suffix, img) in [
        ("height", &maps.height),
        ("normal", &maps.normal),
        ("orm", &maps.orm),
    ] {
        let path = dir.join(format!("{stem}.{suffix}.png"));
        img.save_png_data(&path)
            .with_context(|| format!("writing {}", path.display()))?;
    }

    Ok(())
}
