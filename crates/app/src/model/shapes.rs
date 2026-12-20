//! Mesh geometry of the 3D preview's models, as plain vertex data with UVs in texture
//! repetitions, so displacement can move vertices before upload.
//!
//! Every model fits a radius-1 ball around the origin, except the ground plane.

use std::f32::consts::{PI, TAU};

use seamsmith_core::project::Shape;

/// One vertex: position, unit normal, texture coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// Position in model units.
    pub pos: [f32; 3],
    /// Unit surface normal.
    pub normal: [f32; 3],
    /// Texture coordinate, one unit per texture repetition.
    pub uv: [f32; 2],
}

/// Indexed triangle mesh, counter-clockwise from outside.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    /// Vertices.
    pub vertices: Vec<Vertex>,
    /// Triangle list into [`Geometry::vertices`].
    pub indices: Vec<u32>,
}

/// Grid resolution along the longer parameter of each model.
const DETAIL: u32 = 192;

/// The geometry of `shape`, with its UVs scaled by `repeat`.
pub fn build(shape: Shape, repeat: f32) -> Geometry {
    let mut geometry = match shape {
        Shape::UvSphere => uv_sphere(),
        Shape::CubeSphere => cube(true),
        Shape::Cube => cube(false),
        Shape::Torus => torus(),
        Shape::Cylinder => cylinder(),
        Shape::Plane => plane(),
    };

    for v in &mut geometry.vertices {
        v.uv = v.uv.map(|c| c * repeat);
    }

    geometry
}

/// Latitude/longitude sphere; `u` once around, `v` pole to pole.
fn uv_sphere() -> Geometry {
    grid(DETAIL, DETAIL / 2, |u, v| {
        let (sin_t, cos_t) = (v * PI).sin_cos();
        let (sin_p, cos_p) = (u * TAU).sin_cos();
        let n = [sin_t * sin_p, cos_t, sin_t * cos_p];
        Vertex {
            pos: n,
            normal: n,
            uv: [u, v],
        }
    })
}

/// Torus with major radius 0.7 and minor 0.3; the texture wraps once each way, twice as
/// wide around the ring as across the tube.
fn torus() -> Geometry {
    let (major, minor) = (0.7, 0.3);
    grid(DETAIL, DETAIL / 2, |u, v| {
        let (sin_a, cos_a) = (u * TAU).sin_cos();
        let (sin_b, cos_b) = (v * TAU).sin_cos();
        // v runs downwards over the outside, like the sphere, so the winding matches.
        let normal = [cos_b * sin_a, -sin_b, cos_b * cos_a];
        let ring = major + minor * cos_b;
        Vertex {
            pos: [ring * sin_a, -minor * sin_b, ring * cos_a],
            normal,
            uv: [u * 2.0, v],
        }
    })
}

/// Open cylinder of radius 0.6 and height 4, the texture around once and up as often as
/// keeps texels square: a trunk section whose open ends lie outside the default view.
fn cylinder() -> Geometry {
    let (radius, height) = (0.6_f32, 4.0_f32);
    let vertical = height / (TAU * radius);
    grid(DETAIL, DETAIL / 2, |u, v| {
        let (s, c) = (u * TAU).sin_cos();
        Vertex {
            pos: [radius * s, height * (0.5 - v), radius * c],
            normal: [s, 0.0, c],
            uv: [u, v * vertical],
        }
    })
}

/// Ground plane of 60 × 60 units at `y = -1`, one tile per 2 units like a cube face: wide
/// enough that fog, not its edge, ends it.
fn plane() -> Geometry {
    let half = 30.0;
    grid(DETAIL, DETAIL, |u, v| Vertex {
        pos: [(u - 0.5) * 2.0 * half, -1.0, (v - 0.5) * 2.0 * half],
        normal: [0.0, 1.0, 0.0],
        uv: [u * half, v * half],
    })
}

/// A cube of half-size 0.62 (or, `inflated`, a sphere made from one): six faces with the
/// whole texture on each.
fn cube(inflated: bool) -> Geometry {
    // (normal, u axis, v axis): u and v run right and down on the face seen from outside.
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
    ];

    let mut geometry = Geometry::default();
    for (n, du, dv) in faces {
        let face = grid(DETAIL / 2, DETAIL / 2, |u, v| {
            let (a, b) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
            let p: [f32; 3] = std::array::from_fn(|i| n[i] + a * du[i] + b * dv[i]);
            if inflated {
                let len = p.iter().map(|c| c * c).sum::<f32>().sqrt();
                let s = p.map(|c| c / len);
                Vertex {
                    pos: s,
                    normal: s,
                    uv: [u, v],
                }
            } else {
                Vertex {
                    pos: p.map(|c| c * 0.62),
                    normal: n,
                    uv: [u, v],
                }
            }
        });
        append(&mut geometry, face);
    }

    geometry
}

/// Append `other`, offsetting its indices.
fn append(into: &mut Geometry, other: Geometry) {
    let base = u32::try_from(into.vertices.len()).expect("meshes stay below 4 billion vertices");
    into.vertices.extend(other.vertices);
    into.indices
        .extend(other.indices.into_iter().map(|i| i + base));
}

/// A `(columns + 1) × (rows + 1)` vertex grid over `u, v ∈ [0, 1]`, triangulated so faces
/// point outwards for the parametrisations above (u around, v down).
fn grid(columns: u32, rows: u32, vertex: impl Fn(f32, f32) -> Vertex) -> Geometry {
    #[expect(clippy::cast_precision_loss, reason = "grid sizes are small")]
    let vertices = (0..=rows)
        .flat_map(|r| (0..=columns).map(move |c| (c, r)))
        .map(|(c, r)| vertex(c as f32 / columns as f32, r as f32 / rows as f32))
        .collect();

    let row = columns + 1;
    let mut indices = Vec::new();
    for r in 0..rows {
        for c in 0..columns {
            let a = r * row + c;
            let b = a + row;
            indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }

    Geometry { vertices, indices }
}

#[cfg(test)]
mod tests {
    //! Winding and normals of every model.

    use super::*;

    /// Cross product.
    fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    /// Every non-degenerate triangle faces the way its vertex normals point.
    #[test]
    fn triangles_face_outwards() {
        for shape in [
            Shape::UvSphere,
            Shape::CubeSphere,
            Shape::Cube,
            Shape::Torus,
            Shape::Cylinder,
            Shape::Plane,
        ] {
            let g = build(shape, 1.0);
            let mut wrong = 0;
            for t in g.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| g.vertices[i as usize]);
                let e1: [f32; 3] = std::array::from_fn(|i| b.pos[i] - a.pos[i]);
                let e2: [f32; 3] = std::array::from_fn(|i| c.pos[i] - a.pos[i]);
                let face = cross(e1, e2);
                let area: f32 = face.iter().map(|x| x * x).sum::<f32>().sqrt();
                let along: f32 = (0..3)
                    .map(|i| face[i] * (a.normal[i] + b.normal[i] + c.normal[i]))
                    .sum();
                if area > 1e-9 && along <= 0.0 {
                    wrong += 1;
                }
            }

            assert_eq!(wrong, 0, "{shape:?}: {wrong} inward triangles");
        }
    }

    /// Normals are unit length and UVs scale with `repeat`.
    #[test]
    fn normals_and_repeat() {
        let base = build(Shape::Torus, 1.0);
        let doubled = build(Shape::Torus, 2.0);
        for (v, d) in base.vertices.iter().zip(&doubled.vertices) {
            let len: f32 = v.normal.iter().map(|x| x * x).sum::<f32>().sqrt();
            assert!((len - 1.0).abs() < 1e-4);
            assert!((d.uv[0] - 2.0 * v.uv[0]).abs() < 1e-5);
        }
    }
}
