//! Headless run of every tiling op on one image: writes each result and a 2×2 repetition of
//! it as PNGs, and prints seam scores and timings.
//!
//! `cargo run --release -p seamsmith-core --example tile -- photo.jpg out/`

use std::path::{Path, PathBuf};
use std::time::Instant;

use seamsmith_core::metrics::seam_score;
use seamsmith_core::ops::{Delight, EdgeBlend, Offset, Quilt, SeamRepair};
use seamsmith_core::{Image, Op, Texture};

/// Load the image, run each op chain, write the results.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let input = PathBuf::from(args.next().ok_or("usage: tile <image> <out-dir>")?);
    let out = PathBuf::from(args.next().ok_or("usage: tile <image> <out-dir>")?);
    std::fs::create_dir_all(&out)?;

    let source = Image::load(&input)?;
    let flat = Delight::default().apply(&source);
    write(&out, "0_source", &source)?;
    write(&out, "1_delight", &flat)?;

    let ops = [
        ("2_offset", Op::Offset(Offset::default())),
        ("3_edge_blend", Op::EdgeBlend(EdgeBlend::default())),
        ("4_seam_repair", Op::SeamRepair(SeamRepair::default())),
        ("5_quilt", Op::Quilt(Quilt::default())),
    ];
    let flat = Texture::new(flat);
    for (name, op) in ops {
        let started = Instant::now();
        let result = op.apply(&[&flat]).color;
        let ms = started.elapsed().as_millis();
        println!(
            "{name:16} {ms:6} ms  seam ×{:.2}",
            seam_score(&result).ratio()
        );
        write(&out, name, &result)?;
    }

    Ok(())
}

/// Write `img` as `<name>.png` and its 2×2 repetition as `<name>_2x2.png`.
fn write(dir: &Path, name: &str, img: &Image) -> Result<(), Box<dyn std::error::Error>> {
    let (w, h) = (img.width(), img.height());
    let tiled = Image::from_fn(2 * w, 2 * h, |x, y| img.get(x % w, y % h));
    img.save_png(&dir.join(format!("{name}.png")), false)?;
    tiled.save_png(&dir.join(format!("{name}_2x2.png")), false)?;
    Ok(())
}
