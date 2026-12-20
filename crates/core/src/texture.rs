//! A texture: a colour image and the material maps that come with it.
//!
//! Material libraries ship a set of files per material: colour, normal, roughness, ambient
//! occlusion, displacement, sometimes metalness. Opening the colour file finds its siblings
//! by name ([`Texture::load`]), so every op works on the whole set: ops that move pixels make
//! their choices on the colour and apply the same moves to every map.
//!
//! ```mermaid
//! flowchart LR
//!     A[Bark_Color.jpg] --> B[find siblings by name]
//!     B --> C[NormalGL, Roughness, AO, Displacement]
//!     A --> D[Texture]
//!     C --> D
//! ```

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::image::{Error, Image};

/// A kind of material map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Channel {
    /// Tangent-space normals, green up (OpenGL / glTF convention), stored as `n * 0.5 + 0.5`.
    Normal,
    /// Perceptual roughness, `0` mirror to `1` chalk, in every colour channel.
    Roughness,
    /// Ambient occlusion, `0` fully occluded to `1` open, in every colour channel.
    Occlusion,
    /// Height (displacement), `0` low to `1` high, in every colour channel.
    Height,
    /// Metalness, `0` dielectric to `1` metal, in every colour channel.
    Metallic,
}

impl Channel {
    /// Every channel, in display order.
    pub const ALL: [Self; 5] = [
        Self::Normal,
        Self::Roughness,
        Self::Occlusion,
        Self::Height,
        Self::Metallic,
    ];

    /// Short human-readable name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Roughness => "roughness",
            Self::Occlusion => "occlusion",
            Self::Height => "height",
            Self::Metallic => "metallic",
        }
    }
}

/// A colour image plus the material maps that belong to it, all of the colour's size.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    /// Base colour in linear light.
    pub color: Image,
    /// The maps the texture has; a missing one is derived from the colour where needed.
    pub maps: BTreeMap<Channel, Image>,
}

impl Texture {
    /// A texture with a colour image and no maps.
    #[must_use]
    pub fn new(color: Image) -> Self {
        Self {
            color,
            maps: BTreeMap::new(),
        }
    }

    /// Load the colour image at `path` and the maps lying next to it under the same name
    /// (see [`sibling_maps`]). Maps whose size differs from the colour's are skipped.
    ///
    /// # Errors
    ///
    /// [`Error::Codec`] if the colour or one of the found maps cannot be decoded.
    pub fn load(path: &Path) -> Result<Self, Error> {
        let mut texture = Self::new(Image::load(path)?);
        for found in sibling_maps(path) {
            let mut image = Image::load_data(&found.path)?;
            if found.flip_green {
                image = flip_green(&image);
            }

            for (channel, map) in found.split(image) {
                if same_size(&map, &texture.color) {
                    texture.maps.entry(channel).or_insert(map);
                }
            }
        }

        Ok(texture)
    }

    /// Apply `f` to the colour and to every map: for ops that move pixels the same way in all.
    #[must_use]
    pub fn map_each(&self, f: impl Fn(&Image) -> Image) -> Self {
        Self {
            color: f(&self.color),
            maps: self.maps.iter().map(|(&c, m)| (c, f(m))).collect(),
        }
    }

    /// The same maps with a new colour image of the same size.
    #[must_use]
    pub fn with_color(&self, color: Image) -> Self {
        Self {
            color,
            maps: self.maps.clone(),
        }
    }
}

/// Whether `a` and `b` have the same size.
fn same_size(a: &Image, b: &Image) -> bool {
    (a.width(), a.height()) == (b.width(), b.height())
}

/// Bring blended normals (of a normal map) back to unit length, so mixed normals do not
/// flatten.
#[must_use]
pub fn renormalize_normals(img: &Image) -> Image {
    Image::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get(x, y);
        let n: [f32; 3] = std::array::from_fn(|c| p[c] * 2.0 - 1.0);
        let len = n.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
        [
            n[0] / len * 0.5 + 0.5,
            n[1] / len * 0.5 + 0.5,
            n[2] / len * 0.5 + 0.5,
            p[3],
        ]
    })
}

/// A DirectX normal map (green down) as an OpenGL one (green up), or back.
fn flip_green(img: &Image) -> Image {
    Image::from_fn(img.width(), img.height(), |x, y| {
        let [r, g, b, a] = img.get(x, y);
        [r, 1.0 - g, b, a]
    })
}

/// A map file found next to a colour image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundMap {
    /// The file.
    pub path: PathBuf,
    /// What it holds.
    pub kind: MapKind,
    /// It is a DirectX normal map; its green is flipped on load.
    pub flip_green: bool,
}

/// What a map file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapKind {
    /// One channel.
    Single(Channel),
    /// Occlusion in red, roughness in green, metalness in blue (Poly Haven's `arm`).
    Packed,
}

impl FoundMap {
    /// The channels in the loaded `image`.
    fn split(&self, image: Image) -> Vec<(Channel, Image)> {
        match self.kind {
            MapKind::Single(channel) => vec![(channel, image)],
            MapKind::Packed => [Channel::Occlusion, Channel::Roughness, Channel::Metallic]
                .into_iter()
                .zip(0..)
                .map(|(channel, c)| (channel, grey(&image, c)))
                .collect(),
        }
    }
}

/// Channel `c` of `img` in red, green and blue.
fn grey(img: &Image, c: usize) -> Image {
    Image::from_fn(img.width(), img.height(), |x, y| {
        let v = img.get(x, y)[c];
        [v, v, v, 1.0]
    })
}

/// Name parts that mark a colour file, lower case.
const COLOR_WORDS: [&str; 7] = [
    "basecolor",
    "base_color",
    "albedo",
    "diffuse",
    "color",
    "diff",
    "col",
];

/// Name parts that mark each map file, lower case, in order of preference.
const MAP_WORDS: [(&str, MapKind, bool); 18] = [
    ("normalgl", MapKind::Single(Channel::Normal), false),
    ("nor_gl", MapKind::Single(Channel::Normal), false),
    ("normal_gl", MapKind::Single(Channel::Normal), false),
    ("normaldx", MapKind::Single(Channel::Normal), true),
    ("nor_dx", MapKind::Single(Channel::Normal), true),
    ("normal_dx", MapKind::Single(Channel::Normal), true),
    ("normal", MapKind::Single(Channel::Normal), false),
    ("roughness", MapKind::Single(Channel::Roughness), false),
    ("rough", MapKind::Single(Channel::Roughness), false),
    (
        "ambientocclusion",
        MapKind::Single(Channel::Occlusion),
        false,
    ),
    ("occlusion", MapKind::Single(Channel::Occlusion), false),
    ("ao", MapKind::Single(Channel::Occlusion), false),
    ("displacement", MapKind::Single(Channel::Height), false),
    ("height", MapKind::Single(Channel::Height), false),
    ("disp", MapKind::Single(Channel::Height), false),
    ("metalness", MapKind::Single(Channel::Metallic), false),
    ("metallic", MapKind::Single(Channel::Metallic), false),
    ("arm", MapKind::Packed, false),
];

/// Image file extensions the loader reads.
const EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "tga", "tif", "tiff", "webp"];

/// The map files next to the colour image at `path`: files named like it with the colour
/// word (`Color`, `diff`, `albedo`, …) swapped for a map word (`NormalGL`, `rough`, `AO`,
/// `Displacement`, …), in any case and with any image extension. Covers the naming of
/// ambientCG (`Bark012_1K-JPG_Color.jpg`) and Poly Haven (`bark_willow_diff_1k.jpg`). One
/// file per kind; empty when the name has no colour word.
#[must_use]
pub fn sibling_maps(path: &Path) -> Vec<FoundMap> {
    let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) else {
        return Vec::new();
    };

    let stem = stem.to_string_lossy().to_lowercase();
    let Some((before, after)) = split_at_color_word(&stem) else {
        return Vec::new();
    };

    let files = image_files(dir);
    let mut found: Vec<FoundMap> = Vec::new();
    for (word, kind, flip_green) in MAP_WORDS {
        if found.iter().any(|f| f.kind == kind) {
            continue;
        }

        let wanted = format!("{before}{word}{after}");
        if let Some((path, _)) = files.iter().find(|(_, s)| *s == wanted) {
            found.push(FoundMap {
                path: path.clone(),
                kind,
                flip_green,
            });
        }
    }

    found
}

/// The parts of a lower-case file stem around its colour word, which must stand between
/// separators (`_`, `-`, `.`, space) or at an end.
fn split_at_color_word(stem: &str) -> Option<(&str, &str)> {
    let is_separator = |c: Option<char>| c.is_none_or(|c| matches!(c, '_' | '-' | '.' | ' '));
    COLOR_WORDS.iter().find_map(|word| {
        stem.match_indices(word).find_map(|(at, _)| {
            let end = at + word.len();
            let bounded = is_separator(stem[..at].chars().next_back())
                && is_separator(stem[end..].chars().next());
            bounded.then(|| (&stem[..at], &stem[end..]))
        })
    })
}

/// The image files in `dir` with their lower-case stems.
fn image_files(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str()))
        })
        .filter_map(|p| {
            let stem = p.file_stem()?.to_string_lossy().to_lowercase();
            Some((p, stem))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    //! Sibling discovery for the common library namings, and normal helpers.

    use super::*;

    /// A fresh empty directory under the system temp dir.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("seamsmith-texture-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Create empty files named `names` in `dir`.
    fn touch(dir: &Path, names: &[&str]) {
        for name in names {
            std::fs::write(dir.join(name), b"").unwrap();
        }
    }

    /// The kinds found next to `colour` in `dir`.
    fn kinds(dir: &Path, colour: &str) -> Vec<(MapKind, bool)> {
        sibling_maps(&dir.join(colour))
            .into_iter()
            .map(|f| (f.kind, f.flip_green))
            .collect()
    }

    /// ambientCG names: CamelCase words after the resolution tag.
    #[test]
    fn finds_ambientcg_maps() {
        let dir = scratch("acg");
        touch(
            &dir,
            &[
                "Bark012_1K-JPG_Color.jpg",
                "Bark012_1K-JPG_NormalGL.jpg",
                "Bark012_1K-JPG_NormalDX.jpg",
                "Bark012_1K-JPG_Roughness.jpg",
                "Bark012_1K-JPG_AmbientOcclusion.jpg",
                "Bark012_1K-JPG_Displacement.jpg",
                "Bark013_1K-JPG_Roughness.jpg",
            ],
        );
        let found = kinds(&dir, "Bark012_1K-JPG_Color.jpg");
        assert_eq!(
            found,
            vec![
                (MapKind::Single(Channel::Normal), false),
                (MapKind::Single(Channel::Roughness), false),
                (MapKind::Single(Channel::Occlusion), false),
                (MapKind::Single(Channel::Height), false),
            ]
        );
    }

    /// Poly Haven names: lower case, the word before the resolution, a packed `arm` map.
    #[test]
    fn finds_polyhaven_maps() {
        let dir = scratch("ph");
        touch(
            &dir,
            &[
                "bark_willow_diff_1k.jpg",
                "bark_willow_nor_dx_1k.jpg",
                "bark_willow_arm_1k.jpg",
                "bark_willow_disp_1k.png",
            ],
        );
        let found = kinds(&dir, "bark_willow_diff_1k.jpg");
        assert_eq!(
            found,
            vec![
                (MapKind::Single(Channel::Normal), true),
                (MapKind::Single(Channel::Height), false),
                (MapKind::Packed, false),
            ]
        );
    }

    /// A name without a colour word, or with one inside another word, finds nothing.
    #[test]
    fn needs_a_colour_word() {
        let dir = scratch("none");
        touch(&dir, &["colorful_rock.jpg", "colorful_rock_normal.jpg"]);
        assert_eq!(kinds(&dir, "colorful_rock.jpg"), Vec::new());
    }

    /// Renormalising restores unit length and keeps direction.
    #[test]
    fn renormalises() {
        let half = Image::from_fn(1, 1, |_, _| [0.5, 0.5, 0.75, 1.0]);
        let n = renormalize_normals(&half).get(0, 0);
        assert!((n[2] - 1.0).abs() < 1e-6 && (n[0] - 0.5).abs() < 1e-6);
    }
}
