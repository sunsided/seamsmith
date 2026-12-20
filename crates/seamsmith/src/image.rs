//! Linear-light RGBA images, the one pixel format every op works in.
//!
//! Files hold sRGB-encoded 8- or 16-bit data. [`Image::load`] decodes to linear `f32`, ops
//! blend in linear light, and [`Image::to_rgba8_srgb`] / [`Image::save_png`] encode back.

use std::path::Path;

/// One pixel: linear red, green, blue and straight (non-premultiplied) alpha, nominally `0..=1`.
pub type Rgba = [f32; 4];

/// Errors of loading or saving images.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Decoding, encoding or file access failed in the `image` crate.
    #[error(transparent)]
    Codec(#[from] image::ImageError),
}

/// A `width × height` image of linear-light [`Rgba`] pixels, row-major from the top-left.
///
/// Never empty: both dimensions are at least 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Columns; at least 1.
    width: usize,
    /// Rows; at least 1.
    height: usize,
    /// `width * height` pixels, row-major.
    pixels: Vec<Rgba>,
}

impl Image {
    /// A `width × height` image filled with `fill`.
    ///
    /// # Panics
    ///
    /// Panics if either dimension is 0.
    #[must_use]
    pub fn new(width: usize, height: usize, fill: Rgba) -> Self {
        assert!(width > 0 && height > 0, "image dimensions must be non-zero");
        Self {
            width,
            height,
            pixels: vec![fill; width * height],
        }
    }

    /// An image whose pixel at `(x, y)` is `f(x, y)`.
    ///
    /// # Panics
    ///
    /// Panics if either dimension is 0.
    #[must_use]
    pub fn from_fn(width: usize, height: usize, mut f: impl FnMut(usize, usize) -> Rgba) -> Self {
        assert!(width > 0 && height > 0, "image dimensions must be non-zero");
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();

        Self {
            width,
            height,
            pixels,
        }
    }

    /// Columns; at least 1.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Rows; at least 1.
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    /// All pixels, row-major from the top-left.
    #[must_use]
    pub fn pixels(&self) -> &[Rgba] {
        &self.pixels
    }

    /// All pixels, mutable, row-major from the top-left.
    pub fn pixels_mut(&mut self) -> &mut [Rgba] {
        &mut self.pixels
    }

    /// The pixel at `(x, y)`.
    ///
    /// # Panics
    ///
    /// Panics if `(x, y)` lies outside the image.
    #[must_use]
    pub fn get(&self, x: usize, y: usize) -> Rgba {
        assert!(x < self.width && y < self.height, "pixel out of bounds");
        self.pixels[y * self.width + x]
    }

    /// Overwrite the pixel at `(x, y)`.
    ///
    /// # Panics
    ///
    /// Panics if `(x, y)` lies outside the image.
    pub fn set(&mut self, x: usize, y: usize, value: Rgba) {
        assert!(x < self.width && y < self.height, "pixel out of bounds");
        self.pixels[y * self.width + x] = value;
    }

    /// The pixel at `(x, y)` with both coordinates taken modulo the size: the image as a torus.
    #[must_use]
    pub fn get_wrapped(&self, x: isize, y: isize) -> Rgba {
        let (x, y) = self.wrap(x, y);
        self.pixels[y * self.width + x]
    }

    /// Overwrite the pixel at `(x, y)` taken modulo the size.
    pub fn set_wrapped(&mut self, x: isize, y: isize, value: Rgba) {
        let (x, y) = self.wrap(x, y);
        self.pixels[y * self.width + x] = value;
    }

    /// `(x, y)` reduced into the image, as on a torus.
    #[must_use]
    pub fn wrap(&self, x: isize, y: isize) -> (usize, usize) {
        (wrap_index(x, self.width), wrap_index(y, self.height))
    }

    /// The pixel at `(x, y)` with coordinates clamped to the edge.
    #[must_use]
    pub fn get_clamped(&self, x: isize, y: isize) -> Rgba {
        let x = x.clamp(0, to_isize(self.width) - 1).unsigned_abs();
        let y = y.clamp(0, to_isize(self.height) - 1).unsigned_abs();
        self.pixels[y * self.width + x]
    }

    /// Per-channel mean over all pixels.
    #[must_use]
    pub fn mean(&self) -> Rgba {
        let mut sum = [0.0f64; 4];
        for p in &self.pixels {
            for (s, v) in sum.iter_mut().zip(p) {
                *s += f64::from(*v);
            }
        }

        #[expect(
            clippy::cast_precision_loss,
            reason = "pixel counts fit f64's mantissa"
        )]
        let n = self.pixels.len() as f64;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "means of f32 samples fit f32"
        )]
        sum.map(|s| (s / n) as f32)
    }

    /// Load an image file and decode it from sRGB to linear light.
    ///
    /// # Errors
    ///
    /// [`Error::Codec`] if the file cannot be read or decoded.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let decoded = image::open(path)?.into_rgba32f();
        Ok(Self::from_srgb_f32(&decoded))
    }

    /// Decode an in-memory image file from sRGB to linear light.
    ///
    /// # Errors
    ///
    /// [`Error::Codec`] if the bytes are not a supported image.
    pub fn load_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let decoded = image::load_from_memory(bytes)?.into_rgba32f();
        Ok(Self::from_srgb_f32(&decoded))
    }

    /// Load an image file of data (normals, roughness, height): values as stored, `0..=1`,
    /// without the sRGB transfer function. A grey file fills red, green and blue alike.
    ///
    /// # Errors
    ///
    /// [`Error::Codec`] if the file cannot be read or decoded.
    pub fn load_data(path: &Path) -> Result<Self, Error> {
        let decoded = image::open(path)?.into_rgba32f();
        let (width, height) = decoded.dimensions();
        Ok(Self::from_fn(width as usize, height as usize, |x, y| {
            decoded.get_pixel(to_u32(x), to_u32(y)).0
        }))
    }

    /// Convert decoded sRGB-encoded floats to linear light.
    fn from_srgb_f32(decoded: &image::Rgba32FImage) -> Self {
        let (width, height) = decoded.dimensions();
        Self::from_fn(width as usize, height as usize, |x, y| {
            let p = decoded.get_pixel(to_u32(x), to_u32(y)).0;
            [
                srgb_to_linear(p[0]),
                srgb_to_linear(p[1]),
                srgb_to_linear(p[2]),
                p[3],
            ]
        })
    }

    /// Encode to sRGB 8-bit RGBA bytes, row-major, 4 bytes per pixel.
    #[must_use]
    pub fn to_rgba8_srgb(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|&[r, g, b, a]| {
                [linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b), a].map(quantize8)
            })
            .collect()
    }

    /// Encode to sRGB 16-bit RGBA samples, row-major, 4 samples per pixel.
    #[must_use]
    pub fn to_rgba16_srgb(&self) -> Vec<u16> {
        self.pixels
            .iter()
            .flat_map(|&[r, g, b, a]| {
                [linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(b), a].map(quantize16)
            })
            .collect()
    }

    /// Save the raw channel values as a 16-bit PNG, without sRGB encoding: for data textures
    /// such as the Gaussianised stochastic texture.
    ///
    /// # Errors
    ///
    /// [`Error::Codec`] if encoding or writing the file fails.
    ///
    /// # Panics
    ///
    /// Panics if a dimension exceeds `u32::MAX`, which [`Image::load`] can never produce.
    pub fn save_png_data(&self, path: &Path) -> Result<(), Error> {
        let samples: Vec<u16> = self
            .pixels
            .iter()
            .flatten()
            .copied()
            .map(quantize16)
            .collect();
        let buffer = image::ImageBuffer::<image::Rgba<u16>, _>::from_raw(
            to_u32(self.width),
            to_u32(self.height),
            samples,
        )
        .expect("buffer length is width * height * 4 by construction");
        buffer.save_with_format(path, image::ImageFormat::Png)?;
        Ok(())
    }

    /// The image at half the size in each axis (rounded down, at least 1), averaging 2×2
    /// blocks in linear light: the next level of a mip chain. The sizes match the GPU's
    /// `max(1, size >> level)` rule, so a chain uploads as-is; an odd last row or column is
    /// left out.
    #[must_use]
    pub fn half(&self) -> Self {
        let (w, h) = ((self.width / 2).max(1), (self.height / 2).max(1));
        Self::from_fn(w, h, |x, y| {
            let at = |dx: usize, dy: usize| {
                self.get(
                    (2 * x + dx).min(self.width - 1),
                    (2 * y + dy).min(self.height - 1),
                )
            };
            let quad = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            std::array::from_fn(|c| quad.iter().map(|p| p[c]).sum::<f32>() * 0.25)
        })
    }

    /// Save as an sRGB PNG, 16 bits per channel when `sixteen_bit`, else 8.
    ///
    /// # Errors
    ///
    /// [`Error::Codec`] if encoding or writing the file fails.
    ///
    /// # Panics
    ///
    /// Panics if a dimension exceeds `u32::MAX`, which [`Image::load`] can never produce.
    pub fn save_png(&self, path: &Path, sixteen_bit: bool) -> Result<(), Error> {
        let (w, h) = (to_u32(self.width), to_u32(self.height));
        if sixteen_bit {
            let buffer =
                image::ImageBuffer::<image::Rgba<u16>, _>::from_raw(w, h, self.to_rgba16_srgb())
                    .expect("buffer length is width * height * 4 by construction");
            buffer.save_with_format(path, image::ImageFormat::Png)?;
        } else {
            let buffer = image::RgbaImage::from_raw(w, h, self.to_rgba8_srgb())
                .expect("buffer length is width * height * 4 by construction");
            buffer.save_with_format(path, image::ImageFormat::Png)?;
        }

        Ok(())
    }
}

/// `i` reduced into `0..n`, also for negative `i`.
#[must_use]
pub fn wrap_index(i: isize, n: usize) -> usize {
    i.rem_euclid(to_isize(n)).unsigned_abs()
}

/// `v` as `isize`; image dimensions always fit.
///
/// # Panics
///
/// Panics if `v` exceeds `isize::MAX`, which no allocatable image can.
#[must_use]
pub fn to_isize(v: usize) -> isize {
    isize::try_from(v).expect("image dimensions fit isize")
}

/// `v` as `u32`, for the `image` crate's dimensions.
///
/// # Panics
///
/// Panics if `v` exceeds `u32::MAX`, which the `image` crate cannot hold anyway.
#[must_use]
pub fn to_u32(v: usize) -> u32 {
    u32::try_from(v).expect("image dimensions fit u32")
}

/// `v` as `f32`, for coordinates and counts in float maths.
#[must_use]
pub fn to_f32(v: usize) -> f32 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "image coordinates stay far below f32's exact-integer range"
    )]
    let f = v as f32;
    f
}

/// The sRGB electro-optical transfer function: encoded `0..=1` to linear light.
#[must_use]
pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The inverse of [`srgb_to_linear`]: linear light to encoded `0..=1`.
#[must_use]
pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// `v` clamped to `0..=1` and rounded to an 8-bit sample.
#[must_use]
pub fn quantize8(v: f32) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=255 first"
    )]
    let q = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    q
}

/// `v` clamped to `0..=1` and rounded to a 16-bit sample.
#[must_use]
pub fn quantize16(v: f32) -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=65535 first"
    )]
    let q = (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    q
}

#[cfg(test)]
mod tests {
    //! Pixel access, wrapping and transfer-function round trips.

    use super::*;

    /// Negative and overflowing coordinates wrap onto the torus.
    #[test]
    fn wrapped_access() {
        let img = Image::from_fn(3, 2, |x, y| [to_f32(x), to_f32(y), 0.0, 1.0]);
        assert_eq!(img.get_wrapped(-1, -1), img.get(2, 1));
        assert_eq!(img.get_wrapped(4, 3), img.get(1, 1));
    }

    /// Halving follows the GPU's mip sizes: 768 wide gives 10 levels, not 11.
    #[test]
    fn half_matches_gpu_mip_sizes() {
        let mut img = Image::new(768, 5, [0.0; 4]);
        let mut levels = 1;
        while img.width() > 1 || img.height() > 1 {
            img = img.half();
            levels += 1;
            assert_eq!(img.width(), (768 >> (levels - 1)).max(1));
            assert_eq!(img.height(), (5 >> (levels - 1)).max(1));
        }

        assert_eq!(levels, 10);
    }

    /// Every 8-bit sRGB code survives decode to linear and encode back.
    #[test]
    fn srgb_round_trip_8bit() {
        for code in 0..=255u8 {
            let v = f32::from(code) / 255.0;
            assert_eq!(quantize8(linear_to_srgb(srgb_to_linear(v))), code);
        }
    }

    /// PNG save then load returns the same 8-bit pixels.
    #[test]
    fn png_round_trip() {
        let img = Image::from_fn(5, 4, |x, y| {
            [
                srgb_to_linear(to_f32(x) / 4.0),
                srgb_to_linear(to_f32(y) / 3.0),
                0.25,
                1.0,
            ]
        });
        let dir = std::env::temp_dir().join(format!("seamsmith-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rt.png");
        img.save_png(&path, false).unwrap();
        let back = Image::load(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(back.to_rgba8_srgb(), img.to_rgba8_srgb());
    }
}
