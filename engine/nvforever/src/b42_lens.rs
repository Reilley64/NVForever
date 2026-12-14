//! A B42-style scope's lens on the first-person weapon (`nvf_play::b42_scope`, the player's
//! tweak; local patch): B42 Optics' own lens mesh, drawn and driven as its script drives it,
//! and its full-screen vignette.
//!
//! - **The mesh** [observed: `LensN.nif` 0.21b, decoded]: six domed discs of radius 1.34
//!   stacked along the barrel, each a few hundredths apart: from the eye, the glass
//!   (`GLV`, an environment-mapped sheen), the rim shadow (`SHD`, `shad<letter>0.dds`),
//!   the eyebox shadow (`VGN`, `eyebox.dds`: black with a soft hole), the reticle's edge
//!   cover (`AGRDV`), the reticle (`AGRD`, the config's texture) and the picture (`PRJ`,
//!   under a billboard in the file; here faced to the eye as the rest are, which is where
//!   the billboard turns it). Placed at the config's lens (`B42Lens`) times its scale
//!   (`B42LensS`), under the weapon's lens mount (`scope_lens::LensMount`). The glass and
//!   the rims show from the hip too, as in the mod once a scope has been up.
//! - **Driven each frame** [observed: `ln_B42Optics.txt` `B42O9`, `B42OX`, `B42OXa`,
//!   `B42OZ`, `B42OYm`]: the scope's far point (`ISSP`, 1200 units down its axis) is put on
//!   the screen as the original's WorldToScreen would (by the world's camera: the arms'
//!   magnification taken out; a scope moved off the eye without turning counts too,
//!   [`off_axis`]) and gives the eyebox offset; the picture and the reticle
//!   slide by it, the shadow by it and its slide-in, the edge cover by 0.23 of it; the
//!   reticle's scale follows the zoom step, the shadow's ISControl's fore-aft value; the
//!   picture, the reticle and the shadow fade with the aim's timer.
//! - **Clear Scope** (the player's second tweak, after Nexus mod 95022): the eyebox shadow
//!   never moves with the gun, and the picture is clamped at its edge (`scope_view`)
//!   instead of repeated as the mesh's wrap mode has it.
//! - **The vignette** [observed: `B42Optics.xml`, `SetUIFloat … _a (170 * fade)`]:
//!   `UIvignette.dds` over the whole screen and 10 px beyond, under the HUD.

use bevy::camera::visibility::RenderLayers;
use bevy::math::{Affine2, Affine3A};
use bevy::prelude::*;
use nvf_assets::material_anim::Look;
use nvf_assets::model::ModelCtx;
use nvf_assets::nif_material::NifMaterial;
use nvf_play::b42_scope::{self as b42, B42Scope, GunOptics};
use nvf_play::PlayerCamera;

/// On a weapon's lens mount when its lens is a B42 Optics one.
#[derive(Component, Debug, Clone)]
pub struct B42Mount(pub GunOptics);

/// Which disc of the lens mesh a shape is ([module notes](self)).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Picture,
    Reticle,
    Edge,
    Shadow,
    Rim,
    Glass,
}

impl Part {
    /// The part a shape of the mesh is, by its name [observed: `LensN.nif`].
    pub fn of(name: &str) -> Option<Part> {
        match name.to_ascii_uppercase().as_str() {
            "PRJ" => Some(Part::Picture),
            "AGRD" => Some(Part::Reticle),
            "AGRDV" => Some(Part::Edge),
            "VGN" => Some(Part::Shadow),
            "SHD" => Some(Part::Rim),
            "GLV" => Some(Part::Glass),
            _ => None,
        }
    }
}

/// A drawn disc of the lens and its own material.
#[derive(Component, Debug, Clone)]
pub struct B42Shape {
    pub part: Part,
    pub material: Handle<NifMaterial>,
}

/// The lens camera's picture while its scope is up (`scope_view`), kept after it goes so
/// the last picture fades out, as the mod's projection stops before its fade does.
#[derive(Resource, Debug, Default, Clone)]
pub struct B42Picture(pub Option<Handle<Image>>);

/// The full-screen vignette.
#[derive(Component)]
struct Vignette;

/// The picture's place in the file, under its billboard: behind the lens plane, at 0.99
/// [observed: `PRJ` translation (0, 0, −0.05) in `blrd`, scale 0.99; the billboard faces
/// it to the eye, which is −X here].
fn picture_place() -> Affine3A {
    Affine3A::from_translation(Vec3::new(0.05, 0.0, 0.0)) * Affine3A::from_scale(Vec3::splat(0.99))
}

/// The lens mount's turn (`player_body`): the disc's +Z back up the barrel, +Y up.
pub fn mount_turn() -> Quat {
    Quat::from_mat3(&Mat3::from_cols(Vec3::Z, Vec3::Y, Vec3::NEG_X))
}

/// A shape's place under the mount: its own place in the lens (the file's, the picture's
/// as [`picture_place`], the reticle rolled by the config), times the config's scale,
/// turned into the mount's frame.
pub fn shape_place(part: Part, own: Affine3A, g: &GunOptics) -> Transform {
    let own = match part {
        Part::Picture => picture_place(),
        Part::Reticle => own * Affine3A::from_rotation_x(g.roll.to_radians()),
        _ => own,
    };
    let m = Mat4::from_quat(mount_turn().inverse()) * Mat4::from(Affine3A::from_scale(Vec3::splat(g.scale)) * own);
    Transform::from_matrix(m)
}

/// Spawn the lens of `g` under the weapon's lens `mount`; the number of discs made.
pub fn spawn(commands: &mut Commands, models: &mut ModelCtx, mount: Entity, g: &GunOptics) -> usize {
    let path = g.lens_mesh();
    let Some(model) = models.model_swapped(&path, true, &[]) else {
        warn!("b42 scopes: {path} not loaded; the weapon has no lens");
        return 0;
    };
    let reticle = models.textures.get(&g.reticle_texture(), true, &models.data, &mut models.images, models.formats.as_deref());
    if reticle.is_none() {
        warn!("b42 scopes: reticle {} not found; the mesh's own is drawn", g.reticle_texture());
    }
    let rim = models.textures.get(&g.rim_texture(), true, &models.data, &mut models.images, models.formats.as_deref());
    let arms = RenderLayers::layer(crate::sky::ARMS_LAYER);
    let mut made = 0;
    for s in &model.shapes {
        let Some(part) = s.name.as_deref().and_then(Part::of) else { continue };
        let mut m = match part {
            // The picture's material is the lens camera's image, faded (`drive`).
            Part::Picture => nvf_assets::nif_material::nif_material(StandardMaterial {
                base_color: Color::WHITE.with_alpha(0.0),
                unlit: true,
                fog_enabled: false,
                alpha_mode: AlphaMode::Blend,
                ..default()
            }),
            _ => match models.materials.get(&s.material) {
                Some(m) => m.clone(),
                None => continue,
            },
        };
        match part {
            Part::Reticle if reticle.is_some() => m.base.base_color_texture.clone_from(&reticle),
            Part::Rim if rim.is_some() => m.base.base_color_texture.clone_from(&rim),
            _ => {}
        }
        // The reticle and the eyebox shadow show only while the scope does (`drive`).
        if matches!(part, Part::Reticle | Part::Shadow) {
            m.base.base_color.set_alpha(0.0);
        }
        // Drawn as the first-person weapon around it is (docs/design/first-person-depth.md).
        m.extension.first_person = true;
        let material = models.materials.add(m);
        let e = commands
            .spawn((
                Name::new(format!("B42 lens {}", s.name.as_deref().unwrap_or(""))),
                Mesh3d(s.mesh.clone()),
                MeshMaterial3d(material.clone()),
                shape_place(part, s.own, g),
                arms.clone(),
                bevy::light::NotShadowCaster,
                B42Shape { part, material },
            ))
            .id();
        commands.entity(mount).add_child(e);
        made += 1;
    }
    info!("b42 scopes: lens {path} on the weapon, {made} discs, scale {:.3}, reticle {}", g.scale, g.reticle);
    made
}

/// What the discs show this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LensLook {
    pub picture_alpha: f32,
    pub reticle_alpha: f32,
    pub shadow_alpha: f32,
    /// Texture offsets and scales (the mod's texture-transform keys).
    pub picture_uv: [f32; 2],
    pub reticle_uv: [f32; 2],
    pub reticle_scale: f32,
    pub edge_uv: [f32; 2],
    pub shadow_uv: [f32; 2],
    pub shadow_scale: f32,
}

impl LensLook {
    /// The scope down: nothing in the lens but its glass and rims.
    pub const DOWN: LensLook = LensLook {
        picture_alpha: 0.0,
        reticle_alpha: 0.0,
        shadow_alpha: 0.0,
        picture_uv: [0.0; 2],
        reticle_uv: [0.0; 2],
        reticle_scale: 1.0,
        edge_uv: [0.0; 2],
        shadow_uv: [0.0; 2],
        shadow_scale: 1.0,
    };
}

/// The lens's look for the scope's state `b`, its far point at `(x, y)` on the screen as
/// WorldToScreen would put it, and the picture's last offset (kept during a zoom step's
/// impulse) [observed: `B42O9` to `B42OZ`, `B42OYm`].
pub fn look(b: &B42Scope, g: &GunOptics, x: f32, y: f32, last_picture: [f32; 2]) -> LensLook {
    let fade = b.fade();
    let (q, r) = b42::eyebox(x, y);
    let slide = b42::shadow_slide(b.t, b.inward);
    let scale = b42::reticle_scale(g, b.drawn.fov, b.drawn.isc, b.base, b.sight());
    LensLook {
        picture_alpha: b42::picture_alpha(fade),
        reticle_alpha: b42::picture_alpha(fade),
        shadow_alpha: b42::shadow_alpha(fade, b.inward),
        picture_uv: if b.impulse > 0.2 { last_picture } else { [q, r] },
        reticle_uv: [q, r],
        reticle_scale: scale,
        edge_uv: [q * 0.23, r * 0.23],
        // Clear Scope: the shadow only slides in and out with the fade, never with the gun
        // off the eye [design: after Nexus mod 95022].
        shadow_uv: if b.clear { [-slide, slide * 0.7] } else { [q - slide, r + slide * 0.7] },
        shadow_scale: b42::shadow_scale(b.drawn.isc, b.settings.eyebox_scaling),
    }
}

/// A texture transform as the mesh's controllers key it ([`Look::uv_transform`]).
fn uv(offset: [f32; 2], scale: f32) -> Affine2 {
    Look { colour: [0.0; 3], mult: 1.0, uv: offset, scale: [scale; 2], rotate: 0.0, alpha: 1.0, refraction: 0.0 }.uv_transform()
}

/// Write the look into the discs' materials.
fn apply(l: &LensLook, picture: Option<&Handle<Image>>, shapes: &Query<&B42Shape>, materials: &mut Assets<NifMaterial>) {
    for s in shapes {
        let Some(mut m) = materials.get_mut(&s.material) else { continue };
        match s.part {
            Part::Picture => {
                if m.base.base_color_texture.as_ref() != picture {
                    m.base.base_color_texture = picture.cloned();
                }
                m.base.base_color.set_alpha(if picture.is_some() { l.picture_alpha } else { 0.0 });
                m.base.uv_transform = uv(l.picture_uv, 1.0);
            }
            Part::Reticle => {
                m.base.base_color.set_alpha(l.reticle_alpha);
                m.base.uv_transform = uv(l.reticle_uv, l.reticle_scale);
            }
            Part::Edge => m.base.uv_transform = uv(l.edge_uv, l.reticle_scale),
            Part::Shadow => {
                m.base.base_color.set_alpha(l.shadow_alpha);
                m.base.uv_transform = uv(l.shadow_uv, l.shadow_scale);
            }
            Part::Rim | Part::Glass => {}
        }
    }
}

/// How far the scope's axis is off the eye, as the tangents (right, up) of the direction
/// the scope seems to point from the eye: the eye's offset from the axis line, where that
/// line passes the eye's depth, over the lens's depth. For a scope turned off the view
/// this is the direction of its far point, which is what the original measures (`ISSP`
/// 1200 units down the axis, `B42O9`); a scope moved sideways without turning (the
/// weapon's sway lagging a strafe, a clip's kick) counts as the eye leaving the axis too
/// [design: the owner's "vignette when the gun or eye is off-axis"]. Taken where the arms
/// are drawn (`eye`, its frame `right`/`up`/`forward`; the lens `centre` and the `axis`
/// down the barrel), then the arms' magnification `arms_k` taken out: they are drawn
/// `arms_k` times as wide across the view about the eye, their depth kept.
pub fn off_axis(eye: Vec3, (right, up, forward): (Vec3, Vec3, Vec3), centre: Vec3, axis: Vec3, arms_k: f32) -> (f32, f32) {
    let depth = (centre - eye).dot(forward).max(0.1);
    let along = axis.dot(forward);
    if along <= 1e-3 {
        return (0.0, 0.0);
    }
    // The axis line where it passes the eye's depth.
    let at_eye = centre - axis * (depth / along);
    let off = (eye - at_eye) / arms_k.max(1e-3);
    (off.dot(right) / depth, off.dot(up) / depth)
}

/// The point the tangents (right, up) of a direction from the eye give on the screen (0..1,
/// left to right, top to bottom), as the original's WorldToScreen by the world's camera;
/// `tan_half` the view's half-angles' tangents across and up [observed: `B42O9`].
pub fn on_screen((tx, ty): (f32, f32), (tan_half_x, tan_half_y): (f32, f32)) -> (f32, f32) {
    (0.5 + 0.5 * tx / tan_half_x.max(1e-3), 0.5 - 0.5 * ty / tan_half_y.max(1e-3))
}

pub struct B42LensPlugin;

impl Plugin for B42LensPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<B42Picture>().add_systems(Update, (drive, vignette).after(nvf_play::PlaySet::Sync));
    }
}

/// Drive the lens's discs each frame while its scope shows, and once more as it goes.
#[allow(clippy::type_complexity)]
fn drive(
    b: Option<Res<B42Scope>>,
    picture: Res<B42Picture>,
    cams: Query<(&Projection, &GlobalTransform), With<PlayerCamera>>,
    mounts: Query<(&GlobalTransform, &B42Mount)>,
    shapes: Query<&B42Shape>,
    mut materials: ResMut<Assets<NifMaterial>>,
    mut last: Local<([f32; 2], bool)>,
    mut told: Local<(f32, [f32; 2])>,
) {
    let Some(b) = b else { return };
    if shapes.is_empty() {
        return;
    }
    let showing = b.showing();
    if !showing {
        if last.1 {
            apply(&LensLook::DOWN, picture.0.as_ref(), &shapes, &mut materials);
            *last = ([0.0; 2], false);
        }
        return;
    }
    let (Ok((Projection::Perspective(p), cam)), Some((mount, B42Mount(g)))) = (cams.single(), mounts.iter().next()) else { return };
    let frame = (cam.right().as_vec3(), cam.up().as_vec3(), cam.forward().as_vec3());
    // Down the barrel is the mount's −Z (`player_body`).
    let axis = (mount.transform_point(Vec3::NEG_Z) - mount.translation()).normalize_or_zero();
    let (tx, ty) = off_axis(cam.translation(), frame, mount.translation(), axis, b.drawn.arms_k);
    // A zoom step's impulse drops the far point (`ISSP`) 140 units at 1200 at its middle.
    let ty = ty + b42::impulse_drop(b.impulse) / 1200.0;
    let half_y = (p.fov / 2.0).tan();
    let (x, y) = on_screen((tx, ty), (half_y * p.aspect_ratio, half_y));
    let l = look(&b, g, x, y, last.0);
    // The eyebox's offset in the log, a line each time it moves a tenth or the fade ends.
    let moved = (l.reticle_uv[0] - told.1[0]).abs().max((l.reticle_uv[1] - told.1[1]).abs()) >= 0.1;
    if moved || (l.picture_alpha >= 1.0) != (told.0 >= 1.0) {
        *told = (l.picture_alpha, l.reticle_uv);
        info!(
            "b42 scopes: eyebox ({:.2}, {:.2}) from the scope {:.3}, {:.3} off the eye (arms ×{:.2}), picture {:.2}, shadow {:.2}",
            l.reticle_uv[0], l.reticle_uv[1], tx, ty, b.drawn.arms_k, l.picture_alpha, l.shadow_alpha
        );
    }
    apply(&l, picture.0.as_ref(), &shapes, &mut materials);
    *last = (l.picture_uv, true);
}

/// The full-screen vignette at 170/255 of the fade.
fn vignette(mut commands: Commands, b: Option<Res<B42Scope>>, mut models: ModelCtx, mut node: Query<(&mut ImageNode, &mut Visibility), With<Vignette>>, mut tried: Local<bool>) {
    let fade = b.as_deref().filter(|b| b.showing()).map_or(0.0, B42Scope::fade);
    match node.single_mut() {
        Ok((mut image, mut vis)) => {
            let want = if fade > 0.0 { Visibility::Inherited } else { Visibility::Hidden };
            if *vis != want {
                *vis = want;
            }
            let a = 170.0 / 255.0 * fade;
            if (image.color.alpha() - a).abs() > 1e-4 {
                image.color.set_alpha(a);
            }
        }
        Err(_) if fade > 0.0 && !*tried => {
            *tried = true;
            let Some(tex) = models.textures.get(b42::VIGNETTE_TEXTURE, true, &models.data, &mut models.images, models.formats.as_deref()) else {
                warn!("b42 scopes: {} not found; no vignette", b42::VIGNETTE_TEXTURE);
                return;
            };
            commands.spawn((
                Name::new("B42 vignette"),
                Vignette,
                Node { position_type: PositionType::Absolute, left: Val::Px(-10.0), top: Val::Px(-10.0), right: Val::Px(-10.0), bottom: Val::Px(-10.0), ..default() },
                ImageNode { image_mode: NodeImageMode::Stretch, color: Color::srgba(1.0, 1.0, 1.0, 0.0), ..ImageNode::new(tex) },
                GlobalZIndex(-2),
                Pickable::IGNORE,
            ));
        }
        Err(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratslayer() -> GunOptics {
        GunOptics::parse("1.134|-0.764|10.132|0.0006|0|5|0|weapons\\scope\\varmit_o|B42\\Optics\\LensN.nif").unwrap()
    }

    #[test]
    fn the_discs_are_known_by_their_names() {
        assert_eq!(Part::of("PRJ"), Some(Part::Picture));
        assert_eq!(Part::of("agrd"), Some(Part::Reticle));
        assert_eq!(Part::of("AGRDV"), Some(Part::Edge));
        assert_eq!(Part::of("VGN"), Some(Part::Shadow));
        assert_eq!(Part::of("SHD"), Some(Part::Rim));
        assert_eq!(Part::of("GLV"), Some(Part::Glass));
        assert_eq!(Part::of("Backplate"), None);
    }

    #[test]
    fn the_discs_stack_from_the_picture_at_the_back_to_the_glass_at_the_eye() {
        let g = ratslayer();
        let at = |part: Part, x: f32| shape_place(part, Affine3A::from_translation(Vec3::new(x, 0.0, 0.0)), &g).translation;
        // In the mount's frame +Z is toward the eye.
        let picture = at(Part::Picture, 0.0);
        let reticle = at(Part::Reticle, 0.03);
        let shadow = at(Part::Shadow, -0.01);
        let glass = at(Part::Glass, -0.065);
        assert!(picture.z < reticle.z && reticle.z < shadow.z && shadow.z < glass.z, "{picture} {reticle} {shadow} {glass}");
        assert!((picture.z + 0.05 * g.scale).abs() < 1e-5);
        assert!((glass.z - 0.065 * g.scale).abs() < 1e-5);
        // The disc's plane (the mesh's Y-Z) is the mount's X-Y, upright: the mesh's +Y up.
        let t = shape_place(Part::Glass, Affine3A::IDENTITY, &g);
        assert!(t.transform_point(Vec3::Y).abs_diff_eq(Vec3::Y * g.scale, 1e-5));
        assert!(t.transform_point(Vec3::Z).abs_diff_eq(Vec3::X * g.scale, 1e-5), "the mesh's +Z (the shooter's right) to the mount's +X");
    }

    #[test]
    fn the_scope_off_the_eye_is_measured_as_its_far_point_would_be() {
        let frame = (Vec3::X, Vec3::Y, Vec3::NEG_Z);
        let eye = Vec3::ZERO;
        // On the eye: nothing off.
        assert_eq!(off_axis(eye, frame, Vec3::new(0.0, 0.0, -11.0), Vec3::NEG_Z, 1.0), (0.0, 0.0));
        // Turned 0.1 rad to the right about the lens: the far point's direction.
        let axis = Vec3::new(0.1f32.sin(), 0.0, -0.1f32.cos());
        let (tx, ty) = off_axis(eye, frame, Vec3::new(0.0, 0.0, -11.0), axis, 1.0);
        assert!((tx - 0.1f32.tan()).abs() < 1e-5 && ty.abs() < 1e-6, "{tx} {ty}");
        // Moved 1 unit up without turning: as if pointing down by 1/11.
        let (tx, ty) = off_axis(eye, frame, Vec3::new(0.0, 1.0, -11.0), Vec3::NEG_Z, 1.0);
        assert!(tx.abs() < 1e-6 && (ty + 1.0 / 11.0).abs() < 1e-5);
        // Drawn 4x as wide: the same scope, a quarter of it.
        let (_, ty4) = off_axis(eye, frame, Vec3::new(0.0, 4.0, -11.0), Vec3::NEG_Z, 4.0);
        assert!((ty4 - ty).abs() < 1e-6);
        // On the screen: the middle, and a twelfth of it off saturates the eyebox.
        assert_eq!(on_screen((0.0, 0.0), (1.0, 0.75)), (0.5, 0.5));
        let (x, y) = on_screen((1.0 / 6.0, -0.125), (1.0, 0.75));
        assert!((x - (0.5 + 1.0 / 12.0)).abs() < 1e-6 && (y - (0.5 + 1.0 / 12.0)).abs() < 1e-6);
        assert_eq!(b42::eyebox(x, y), (-0.5, 0.5));
    }

    #[test]
    fn the_look_fades_slides_and_holds_the_picture_during_an_impulse() {
        let g = ratslayer();
        let mut b = B42Scope::default();
        b.on = true;
        b.guns.insert(fnv_sim::FormId(1), g.clone());
        b.base = 25.0;
        b.weapon = Some(fnv_sim::FormId(1));
        b.aimed = true;
        b.inward = true;
        b.drawn.fov = 25.0;
        // At the start of the aim: nothing shown, the shadow aside.
        b.t = b42::TIMER_START;
        let l = look(&b, &g, 0.5, 0.5, [0.0; 2]);
        assert_eq!((l.picture_alpha, l.shadow_alpha), (0.0, 0.0));
        assert!((l.shadow_uv[0] + 0.5).abs() < 1e-6 && (l.shadow_uv[1] - 0.35).abs() < 1e-6);
        // Settled and on the eye: all shown, centred.
        b.t = 0.0;
        let l = look(&b, &g, 0.5, 0.5, [0.0; 2]);
        assert_eq!((l.picture_alpha, l.reticle_alpha, l.shadow_alpha), (1.0, 1.0, 1.0));
        assert_eq!((l.picture_uv, l.shadow_uv), ([0.0; 2], [0.0; 2]));
        assert!((l.reticle_scale - 0.2 * 1.134 * 3.14).abs() < 1e-5);
        assert!((l.shadow_scale - 1.1).abs() < 1e-6);
        // The gun pointing right of the eye: picture, reticle and shadow slide, the edge less.
        let l = look(&b, &g, 0.55, 0.5, [0.0; 2]);
        assert!((l.picture_uv[0] + 0.3).abs() < 1e-5 && (l.shadow_uv[0] + 0.3).abs() < 1e-5);
        assert!((l.edge_uv[0] + 0.069).abs() < 1e-5);
        // During a zoom step's impulse the picture keeps its offset.
        b.impulse = 0.5;
        let l = look(&b, &g, 0.55, 0.5, [0.1, 0.2]);
        assert_eq!(l.picture_uv, [0.1, 0.2]);
        // Clear Scope: the shadow stays centred off the eye; the picture still slides.
        b.impulse = 0.0;
        b.clear = true;
        let l = look(&b, &g, 0.55, 0.45, [0.0; 2]);
        assert_eq!(l.shadow_uv, [0.0, 0.0]);
        assert!((l.picture_uv[0] + 0.3).abs() < 1e-5 && (l.picture_uv[1] + 0.3).abs() < 1e-5);
    }
}
