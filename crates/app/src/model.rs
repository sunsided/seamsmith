//! The 3D preview: the texture as a physically based material on a model, lit by a sun, an
//! orbiting lamp and the sky, through game-toolkit's PBR path.
//!
//! The scene fills the window; the camera's lens shift puts the model in the middle of the
//! preview panel, and the opaque side panels cover the rest.
//!
//! ```mermaid
//! flowchart LR
//!     A[result + derived maps] --> B[upload albedo, normal, ORM]
//!     C[shape, repeat, displacement] --> D[rebuild mesh]
//!     B --> E[draw]
//!     D --> E
//! ```

mod shapes;

use std::collections::HashMap;
use std::sync::Arc;

use game_toolkit::prelude::{
    Color, Context, DirectionalLight, Environment, Fog, Lights, MaterialDesc, MaterialId, MeshId,
    MeshInstance, MeshVertex, Painter, PointLight, TextureFilter, TextureId, TextureWrap,
    TonemapCurve, transform,
};
use seamsmith_core::Image;
use seamsmith_core::image::{quantize8, to_u32};
use seamsmith_core::material::{Maps, MaterialSettings};
use seamsmith_core::project::{ModelView, Projection, Shape};

use shapes::Geometry;

/// The triplanar material's shader.
const TRIPLANAR_WGSL: &str = include_str!("shaders/triplanar.wgsl");

/// Vertical field of view of the preview camera.
const FOV_Y: f32 = 0.6;

/// Steepest camera elevation, radians; short of the poles so `up` stays valid.
const MAX_PITCH: f32 = 1.45;

/// Orbit radians per dragged point.
const ORBIT_SPEED: f32 = 0.01;

/// Initial camera angles: yaw and pitch.
const HOME: (f32, f32) = (0.6, 0.35);

/// The uploaded textures of one result.
struct Textures {
    /// Base colour, sRGB; its normal and surface maps are linked to it.
    albedo: TextureId,
    /// Tangent-space normals.
    normal: TextureId,
    /// Occlusion, roughness, metallic.
    orm: TextureId,
}

/// The mesh currently uploaded and what it was built from.
struct Model {
    /// The GPU mesh.
    mesh: MeshId,
    /// What the mesh was built from; rebuilt when any part changes.
    key: MeshKey,
}

/// Everything the mesh's vertices depend on.
#[derive(Clone, PartialEq)]
struct MeshKey {
    /// The model.
    shape: Shape,
    /// UV repetitions.
    repeat: f32,
    /// Displacement amount.
    displacement: f32,
    /// Identity of the height map displaced by, when displacing.
    height: Option<usize>,
}

/// Camera and spin state plus GPU resources.
pub struct ModelScene {
    /// The toolkit's PBR material, for the model's own UVs.
    material: MaterialId,
    /// The same, projected triplanar ([`TRIPLANAR_WGSL`]).
    triplanar: MaterialId,
    /// Tiles per cube face when projecting triplanar, `None` for UVs; from the last
    /// [`Self::prepare_frame`].
    triplanar_repeat: Option<f32>,
    /// Textures of the current result, `None` before the first.
    textures: Option<Textures>,
    /// Height map for displacement.
    height: Option<Arc<Image>>,
    /// The uploaded mesh.
    model: Option<Model>,
    /// Camera angle around the vertical axis, radians.
    yaw: f32,
    /// Camera elevation, radians; kept within ±[`MAX_PITCH`].
    pitch: f32,
    /// Camera distance multiplier; 1 fits the model to the panel.
    zoom: f32,
    /// Accumulated auto-rotation of the model, radians.
    spin: f32,
    /// Seconds the scene has been ticked, for the orbiting lamp.
    clock: f32,
}

impl ModelScene {
    /// Create the material and set up tonemapping.
    pub fn new(ctx: &mut Context) -> Self {
        ctx.gfx.tonemap.curve = TonemapCurve::Agx;
        Self {
            material: ctx.gfx.create_material(&MaterialDesc::pbr()),
            triplanar: ctx.gfx.create_material(
                &MaterialDesc::new("seamsmith.triplanar", TRIPLANAR_WGSL)
                    .with_surface_map()
                    .with_vertex_reach(0.0),
            ),
            triplanar_repeat: None,
            textures: None,
            height: None,
            model: None,
            yaw: HOME.0,
            pitch: HOME.1,
            zoom: 1.0,
            spin: 0.0,
            clock: 0.0,
        }
    }

    /// Put the camera back where it started.
    pub fn reset_view(&mut self) {
        (self.yaw, self.pitch) = HOME;
        self.zoom = 1.0;
    }

    /// Orbit by a drag of `dx`, `dy` points and zoom by `factor` (above 1 moves closer).
    pub fn orbit(&mut self, dx: f32, dy: f32, factor: f32) {
        self.yaw -= dx * ORBIT_SPEED;
        self.pitch = (self.pitch + dy * ORBIT_SPEED).clamp(-MAX_PITCH, MAX_PITCH);
        self.zoom = (self.zoom / factor.max(0.01)).clamp(0.2, 6.0);
    }

    /// Replace the textures with `image` and its derived `maps`.
    pub fn upload(&mut self, ctx: &mut Context, image: &Image, maps: &Maps) {
        self.clear(ctx);
        let gfx = &mut ctx.gfx;
        let (w, h) = (to_u32(image.width()), to_u32(image.height()));
        let albedo = gfx.create_texture_rgba(w, h, &image.to_rgba8_srgb(), Some("model.albedo"));
        let normal =
            gfx.create_texture_rgba_linear(w, h, &data_bytes(&maps.normal), Some("model.normal"));
        let orm = gfx.create_texture_rgba_linear(w, h, &data_bytes(&maps.orm), Some("model.orm"));
        for id in [albedo, normal, orm] {
            gfx.set_texture_wrap(id, TextureWrap::Repeat);
            gfx.set_texture_filter(id, TextureFilter::Smooth);
        }

        gfx.set_normal_map(albedo, Some(normal));
        gfx.set_surface_map(albedo, Some(orm));
        self.textures = Some(Textures {
            albedo,
            normal,
            orm,
        });
        self.height = Some(Arc::new(maps.height.clone()));
    }

    /// Drop the textures, e.g. when the result became an error.
    pub fn clear(&mut self, ctx: &mut Context) {
        if let Some(t) = self.textures.take() {
            for id in [t.albedo, t.normal, t.orm] {
                ctx.gfx.remove_texture(id);
            }
        }
    }

    /// Advance the clock by `dt` seconds, and the spin when auto-rotating.
    pub fn tick(&mut self, dt: f32, view: &ModelView) {
        self.clock += dt;
        if view.auto_rotate {
            self.spin += 0.25 * dt;
        }
    }

    /// Set the camera and lights and bring the mesh up to date; call before the frame's
    /// painter is made.
    pub fn prepare_frame(&mut self, ctx: &mut Context, scene: &SceneParams<'_>) {
        aim_camera(ctx, self, scene);
        ctx.gfx.lights = lights(self.clock, scene.view, self.yaw);
        self.triplanar_repeat =
            (scene.view.projection == Projection::Triplanar).then_some(scene.view.repeat.max(0.01));
        if self.textures.is_some() {
            self.ensure_mesh(ctx, scene.view, scene.material);
        }
    }

    /// Queue the model into `painter`.
    pub fn draw(&self, painter: &mut Painter<'_>) {
        let (Some(textures), Some(model)) = (&self.textures, &self.model) else {
            return;
        };

        let mut instance =
            MeshInstance::new(transform::rotation_y(self.spin), [1.0; 4]).with_pbr(1.0, 1.0);
        let material = match self.triplanar_repeat {
            Some(repeat) => {
                // The triplanar shader reads its tiling from the last param.
                instance.params[3] = repeat;
                self.triplanar
            }
            None => self.material,
        };
        painter.mesh_textured(model.mesh, instance, material, textures.albedo);
    }

    /// Rebuild the mesh when the shape, repeat, displacement or height map changed.
    fn ensure_mesh(&mut self, ctx: &mut Context, view: &ModelView, material: &MaterialSettings) {
        let displacing = material.displacement.abs() > 1e-4;
        let key = MeshKey {
            shape: view.shape,
            repeat: view.repeat,
            displacement: material.displacement,
            height: self
                .height
                .as_ref()
                .filter(|_| displacing)
                .map(|h| Arc::as_ptr(h) as usize),
        };
        if self.model.as_ref().is_some_and(|m| m.key == key) {
            return;
        }

        let mut geometry = shapes::build(view.shape, view.repeat.max(0.01));
        if let (true, Some(height)) = (displacing, &self.height) {
            displace(&mut geometry, height, material.displacement);
        }

        let vertices: Vec<MeshVertex> = geometry
            .vertices
            .iter()
            .map(|v| MeshVertex::new(v.pos, v.normal).with_uv(v.uv))
            .collect();
        if let Some(old) = self.model.take() {
            ctx.gfx.remove_mesh(old.mesh);
        }

        let mesh = ctx.gfx.create_mesh(&vertices, &geometry.indices);
        self.model = Some(Model { mesh, key });
    }
}

/// What a frame of the preview depends on besides the scene's own state.
pub struct SceneParams<'a> {
    /// The preview panel in framebuffer pixels: x, y, width, height.
    pub rect: [f32; 4],
    /// Model settings.
    pub view: &'a ModelView,
    /// Material settings (displacement).
    pub material: &'a MaterialSettings,
}

/// Place the camera on its orbit and shift the lens so the model sits in the panel's centre.
fn aim_camera(ctx: &mut Context, scene_state: &ModelScene, scene: &SceneParams<'_>) {
    let (w, h) = ctx.gfx.size();
    #[expect(clippy::cast_precision_loss, reason = "window sizes are small")]
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let [x, y, rw, rh] = scene.rect;
    let tan = (FOV_Y * 0.5).tan();
    let aspect = w / h;

    // The model (radius 1) fills 80 % of the panel's height at zoom 1.
    let fill = (0.8 * rh / h).max(0.05);
    let distance = scene_state.zoom / (tan * fill);
    let pitch = if scene.view.shape == Shape::Plane {
        scene_state.pitch.max(0.2)
    } else {
        scene_state.pitch
    };
    let (sy, cy) = scene_state.yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();

    let camera = &mut ctx.gfx.camera3d;
    camera.fov_y = FOV_Y;
    camera.target = [0.0, 0.0, 0.0];
    camera.eye = [distance * cp * sy, distance * sp, distance * cp * cy];
    camera.up = [0.0, 1.0, 0.0];
    camera.near = 0.05;
    camera.far = 200.0;
    // The panel's centre in normalised device coordinates (y up).
    let ndc_x = (x + rw * 0.5) / w * 2.0 - 1.0;
    let ndc_y = 1.0 - (y + rh * 0.5) / h * 2.0;
    camera.shift = [-ndc_x * tan * aspect, -ndc_y * tan];
}

/// A warm sun, a slightly cool lamp circling the model, and the sky for reflections.
///
/// Over the ground plane the sun stands low to the side of the camera (`yaw` is the
/// camera's), so it rakes across the relief without glaring off it towards the viewer, and
/// fog hides where the plane ends. With `moving_light`, it sweeps back and forth.
fn lights(time: f32, view: &ModelView, yaw: f32) -> Lights {
    let ground = view.shape == Shape::Plane;
    let angle = if view.moving_light { time * 0.7 } else { 0.8 };
    let (s, c) = angle.sin_cos();
    // High and wide, so it rakes across the surface and models the relief; a low lamp near
    // the camera floods it flat and reads as plastic.
    let (lamp_radius, lamp_height) = if ground { (3.0, 0.6) } else { (2.6, 1.8) };
    Lights {
        ambient: Color::hex(0x9a_a8_c0),
        ambient_intensity: 0.25,
        directional: Some(DirectionalLight {
            direction: if ground {
                ground_sun(time, view.moving_light, yaw)
            } else {
                [-0.4, 0.75, 0.5]
            },
            color: Color::hex(0xff_f0_dc),
            intensity: 1.6,
            shadow: None,
        }),
        points: vec![PointLight {
            position: [lamp_radius * s, lamp_height, lamp_radius * c],
            color: Color::hex(0xd6_e2_f5),
            intensity: 4.0,
            range: 8.0,
            shadow: None,
            cone: None,
        }],
        fog: ground.then_some(Fog {
            color: Color::hex(0x0E_10_14),
            density: 0.035,
            height: None,
        }),
        environment: Some(Environment::sky().with_intensity(0.6)),
        ..Default::default()
    }
}

/// Direction towards the sun over the ground plane: 20° up, square to the side of the camera
/// at `yaw` and a little in front, swinging ±23° around that when `moving`.
fn ground_sun(time: f32, moving: bool, yaw: f32) -> [f32; 3] {
    let swing = if moving {
        0.7 * (time * 0.4).sin()
    } else {
        0.0
    };
    let azimuth = yaw + 0.55 * std::f32::consts::PI + swing;
    let elevation = 0.35_f32;
    let (sa, ca) = azimuth.sin_cos();
    let (se, ce) = elevation.sin_cos();
    [ce * sa, se, ce * ca]
}

/// Move each vertex along its normal by the height at its UV (bilinear, wrapped), centred so
/// mid-height stays put. `amount` is relative to the model's radius.
///
/// Vertices that share a position (the copies along a UV seam, a cube edge or a pole) get
/// the mean of their moves, so the surface stays closed where their UVs or normals differ.
fn displace(geometry: &mut Geometry, height: &Image, amount: f32) {
    let moves: Vec<[f32; 3]> = geometry
        .vertices
        .iter()
        .map(|v| {
            let offset = (sample_wrapped(height, v.uv) - 0.5) * amount;
            v.normal.map(|n| n * offset)
        })
        .collect();

    let mut shared: HashMap<[i32; 3], ([f32; 3], f32)> = HashMap::new();
    for (v, m) in geometry.vertices.iter().zip(&moves) {
        let (sum, count) = shared.entry(weld_key(v.pos)).or_default();
        for i in 0..3 {
            sum[i] += m[i];
        }

        *count += 1.0;
    }

    for v in &mut geometry.vertices {
        let (sum, count) = shared[&weld_key(v.pos)];
        for i in 0..3 {
            v.pos[i] += sum[i] / count;
        }
    }
}

/// `pos` rounded to a 10⁻⁴ grid: equal for copies of one vertex built by different formulas.
fn weld_key(pos: [f32; 3]) -> [i32; 3] {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "model coordinates stay within ±10"
    )]
    pos.map(|c| (c * 1e4).round() as i32)
}

/// The red channel of `img` at `uv` (repetitions), bilinear and wrapped.
fn sample_wrapped(img: &Image, uv: [f32; 2]) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "image sizes are small")]
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (x, y) = (uv[0] * w - 0.5, uv[1] * h - 0.5);
    let (fx, fy) = (x.floor(), y.floor());
    let (tx, ty) = (x - fx, y - fy);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "texel coordinates fit isize"
    )]
    let (ix, iy) = (fx as isize, fy as isize);
    let at = |dx: isize, dy: isize| img.get_wrapped(ix + dx, iy + dy)[0];
    let top = at(0, 0) * (1.0 - tx) + at(1, 0) * tx;
    let bottom = at(0, 1) * (1.0 - tx) + at(1, 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// Raw 8-bit bytes of a data image (no sRGB encoding).
fn data_bytes(img: &Image) -> Vec<u8> {
    img.pixels()
        .iter()
        .flatten()
        .copied()
        .map(quantize8)
        .collect()
}

#[cfg(test)]
mod tests {
    //! Displacement keeps the models closed.

    use super::*;

    /// Copies of a vertex along seams, edges and poles still meet after displacement, with
    /// a height map that differs everywhere.
    #[test]
    fn displacement_keeps_seams_closed() {
        let height = Image::from_fn(37, 23, |x, y| {
            let v = f32::from(u8::try_from((x * 7919 + y * 104_729) % 97).unwrap()) / 96.0;
            [v, v, v, 1.0]
        });
        for shape in [
            Shape::UvSphere,
            Shape::CubeSphere,
            Shape::Cube,
            Shape::Torus,
            Shape::Cylinder,
        ] {
            let mut geometry = shapes::build(shape, 1.0);
            let keys: Vec<[i32; 3]> = geometry.vertices.iter().map(|v| weld_key(v.pos)).collect();
            displace(&mut geometry, &height, 0.2);

            let mut first: HashMap<[i32; 3], [f32; 3]> = HashMap::new();
            for (key, v) in keys.iter().zip(&geometry.vertices) {
                let at = *first.entry(*key).or_insert(v.pos);
                let gap = (0..3).map(|i| (at[i] - v.pos[i]).abs()).fold(0.0, f32::max);
                assert!(gap < 1e-5, "{shape:?}: seam opened by {gap}");
            }
        }
    }
}
