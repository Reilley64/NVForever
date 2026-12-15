//! A cast for the in-world, single-player blackjack camera. Dress a render-only
//! skeleton from each chosen actor's actual outfit and face. Don't move even the
//! *visual* root of the live actor: its bones feed gameplay (limbs::publish_limbs).
//! Only mask its meshes, and only for frames we have a complete replacement for.

use crate::actors::{self, ActorWorld};
use crate::blackjack_view::{fingers, TableStage, CATCH, PICKUP, RELEASE};
use crate::limbs::ActorRig;
use crate::outfits::{Dressed, Equipment};
use bevy::prelude::*;
use fnv_game::blackjack::Seat;
use fnv_sim::FormId;
use nvf_assets::actor::{bind_clip, blend_player, spawn_actor, ActorCtx, ActorParts, PreparedSkeleton};
use nvf_assets::anim_play::{BlendPlayer, Layer};
use nvf_assets::model::ModelCtx;
use nvf_play::blackjack::{BlackjackScreen, Session, Shown, CARD_SECONDS, DEAL_GAP, DISCARD_SECONDS, REVEAL_SECONDS};
use nvf_play::pause::AidTime;
use nvf_play::script::ScriptState;
use std::sync::Arc;

pub struct BlackjackPeoplePlugin;

impl Plugin for BlackjackPeoplePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Cast>()
            .add_systems(First, restore.run_if(|cast: Res<Cast>| !cast.masked.is_empty()))
            .add_systems(
                PostUpdate,
                (assemble, animate).chain()
                    .run_if(|cast: Res<Cast>, stage: Option<Res<TableStage>>| cast.table.is_some() || stage.is_some_and(|s| s.active))
                    .before(bevy::transform::TransformSystems::Propagate)
                    .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
            );
    }
}

#[derive(Resource, Default)]
struct Cast {
    table: Option<(FormId, f32, Entity)>,
    masked: Vec<(Entity, Visibility)>,
}

fn restore(mut cast: ResMut<Cast>, mut shapes: Query<&mut Visibility, With<Mesh3d>>) {
    for (e, before) in cast.masked.drain(..) {
        if let Ok(mut v) = shapes.get_mut(e) {
            *v = before;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Role {
    Dealer,
    Patron { side: f32, inner: bool },
}

// Table REFR -> dealer ACHR, from the local FalloutNV.esm's dealer packages,
// linked markers and placements. Not every table is staffed. In particular don't
// borrow the next table's dealer, a roulette dealer, or any other White Glove.
fn assigned(table: u32) -> Option<u32> {
    Some(match table {
        0x119E6A => 0x11A4EC, // Wrangler
        0x11EDA5 => 0x151DC7, // Tops
        0x151E68 => 0x151DB0,
        0x11E811 => 0x151DAF,
        0x10FA03 => 0x161FE2, // Gomorrah
        0x117131 => 0x171CF0,
        0x11887B => 0x11B1AB, // Ultra-Luxe
        0x0A5722 => 0x162C1B, // Vikki & Vance
        0x0A58D6 => 0x162C1F,
        0x0A59A0 => 0x162C20,
        _ => return None,
    })
}

// NPC_ bases for a cosmetic stand-in only. Never insert ActorRig, RefVisual,
// inventory, AI, or an actor reference for any of the figures on this stage.
fn stand_in(casino: u32) -> Option<u32> {
    Some(match casino {
        0x144C42 => 0x161508,
        0x144C3F => 0x151DC8,
        0x140521 => 0x161FD1,
        0x144C40 => 0x118345,
        0x144C41 => 0x1629D6,
        _ => return None,
    })
}

fn gambler(edid: &str) -> bool {
    let id = edid.to_ascii_lowercase();
    ["vtopsgambler", "vtopsncrgambler", "vgomgambler", "vulncrgambler", "vfsatomicwranglergambler", "vfstouristgamblerwrangler"].into_iter().any(|prefix| id.starts_with(prefix))
}

type Candidates<'w, 's> = Query<'w, 's, (Entity, &'static ActorRig, &'static Dressed, &'static GlobalTransform, &'static InheritedVisibility),
    (Without<crate::locomotion::Dying>, Without<crate::ragdoll::Corpse>, Without<crate::knockouts::KnockedOut>, Without<crate::outfits::PuppetEquipment>)>;

fn live<'a>(stage: Option<&TableStage>, screen: Option<&'a BlackjackScreen>) -> Option<&'a Session> {
    stage.filter(|s| s.active && s.scale.is_finite() && s.scale > 0.0)?;
    screen?.0.as_ref().filter(|s| s.coop.is_none() && s.table_ref.is_some())
}

#[allow(clippy::too_many_arguments)]
fn assemble(
    mut commands: Commands,
    stage: Option<Res<TableStage>>,
    screen: Option<Res<BlackjackScreen>>,
    script: Option<Res<ScriptState>>,
    actors: Option<Res<ActorWorld>>,
    parts: Option<ResMut<ActorParts>>,
    models: Option<ModelCtx>,
    candidates: Candidates,
    mut cast: ResMut<Cast>,
) {
    let session = live(stage.as_deref(), screen.as_deref());
    if let Some((table, opened, root)) = cast.table {
        if session.is_some_and(|s| s.opened == opened) && stage.as_ref().is_some_and(|v| v.table == Some(table)) {
            return;
        }
        commands.entity(root).try_despawn();
        cast.table = None;
    }
    let (Some(s), Some(stage), Some(actors), Some(mut parts), Some(mut models)) = (session, stage, actors, parts, models) else { return };
    let Some(table) = stage.table else { return };
    let mut ctx = ActorCtx { cache: &mut parts, models: &mut models };
    // Dealer and patrons face the counter, not the player's camera. The
    // hole card is the origin, with +Y towards the counter's straight edge.
    let right = stage.counter.cross(Vec3::Y);
    let frame = Transform {
        translation: stage.dealer,
        rotation: Quat::from_mat3(&Mat3::from_cols(right, stage.counter, Vec3::Y)),
        scale: Vec3::splat(stage.scale),
    };
    let root = commands.spawn((Name::new("Blackjack people"), frame, Visibility::Inherited)).id();
    cast.table = Some((table, s.opened, root));

    let player_side = -stage.forward.dot(right);
    let mut nearest = [None; 4];
    if let Some(rt) = script.as_deref().and_then(|s| s.rt.as_ref()) {
        for (entity, rig, _, at, visible) in &candidates {
            let id = FormId(rig.reference);
            let d = (at.translation() - stage.dealer) / stage.scale;
            if !visible.get() || id == FormId::PLAYER_REF || d.length() > 150.0 || d.y.abs() > 51.0 {
                continue;
            }
            let slot = if Some(rig.reference) == assigned(table.0) {
                0
            } else {
                let Some(npc) = actors.actors.npcs.get(&FormId(rig.base)) else { continue };
                if !npc.edid.as_deref().is_some_and(gambler) || d.length() > 98.0 || d.dot(stage.counter) > 15.0 {
                    continue;
                }
                if d.dot(right) < 0.0 { 1 } else { 2 }
            };
            if rt.game.with_player(id) || rt.game.is_coop_actor(id) || rt.game.is_dead(id) || rt.game.is_dying(id) {
                continue;
            }
            reserve(&mut nearest, slot, player_side, entity, d.length_squared());
        }
    }
    let seats = nearest.map(|s| s.map(|(e, _)| e));
    // If the Courier has an end stool, keep the neighbour on the next
    // stool in rather than between the Courier and the camera.
    let patron = |side| Role::Patron { side, inner: player_side * side > 0.70 };
    let spare = Role::Patron { side: if player_side > 0.0 { -1.0 } else { 1.0 }, inner: true };
    for (slot, role) in [Role::Dealer, patron(-1.0), patron(1.0), spare].into_iter().enumerate() {
        let (base, reference, outfit) = if let Some((_, rig, dressed, _, _)) = seats[slot].and_then(|e| candidates.get(e).ok()) {
            (rig.base, rig.reference, Some(Equipment { worn: dressed.worn.clone(), weapon: None, weapon_mods: 0 }))
        } else if role == Role::Dealer {
            let Some(base) = stand_in(s.casino.0) else { continue };
            (base, base, None)
        } else {
            continue;
        };
        let appearance = crate::outfits::appearance(&actors, base, reference, outfit.as_ref());
        let drawn = appearance.ok().and_then(|a| dress(&mut commands, root, &actors, &mut ctx, &a, role, seats[slot])).is_some();
        info!("blackjack people: table {table}, {role:?} base={base:08X} reference={:?} drawn={drawn}", seats[slot].map(|_| FormId(reference)));
    }
    info!("blackjack people: table {table}, seats (dealer, left, right, spare) {seats:?}");
}

// Two gamblers can occupy the same half of the four-stool furniture.
// Pose both, or one original can stay visible inside the other's body.
fn reserve(seats: &mut [Option<(Entity, f32)>; 4], slot: usize, player_side: f32, entity: Entity, distance: f32) {
    let mut candidate = (entity, distance);
    if seats[slot].is_none_or(|(_, d)| distance < d) {
        let Some(displaced) = seats[slot].replace(candidate) else { return };
        candidate = displaced;
    }
    let opposite = if player_side > 0.0 { 1 } else { 2 };
    if slot == opposite && seats[3].is_none_or(|(_, d)| candidate.1 < d) {
        seats[3] = Some(candidate);
    }
}

#[derive(Component)]
struct Person {
    role: Role,
    original: Option<Entity>,
    skeleton: Arc<PreparedSkeleton>,
    height: f32,
    idle: BlendPlayer,
    pose: Vec<Transform>,
}

fn dress(
    commands: &mut Commands,
    root: Entity,
    actors: &ActorWorld,
    ctx: &mut ActorCtx,
    a: &fnv_actor::Appearance,
    role: Role,
    original: Option<Entity>,
) -> Option<()> {
    let path = match role {
        Role::Dealer => r"meshes\characters\_male\idleanims\dynamicidle_nvblackjack_dealeridle.kf",
        Role::Patron { .. } => r"meshes\characters\_male\idleanims\dynamicidle_sitstool.kf",
    };
    let skeleton = ctx.skeleton(&a.skeleton)?;
    let bound = bind_clip(&skeleton, ctx.clip(path)?);
    for name in ["Bip01 Spine", "Bip01 Head", "Bip01 L UpperArm", "Bip01 R UpperArm", "Bip01 L Thigh", "Bip01 R Thigh"] {
        let i = skeleton.by_name.get(name)?;
        if !bound.tracks.iter().any(|(node, _, _)| node == i) {
            return None;
        }
    }
    let mut stats = actors::ActorStats::default();
    let (indices, uses): (Vec<_>, Vec<_>) = actors::part_uses(a, actors, ctx, &mut stats).into_iter().unzip();
    if stats.parts_missing > 0 {
        return None;
    }
    let body = |i: usize| {
        let p = &a.parts[indices[i]];
        p.role == "armor" && actors.actors.armors.get(&p.form).is_some_and(|armor| armor.slots & fnv_actor::resolve::slot::UPPER_BODY != 0)
    };
    let spawned = spawn_actor(commands, root, Transform::IDENTITY, &skeleton, &uses);
    if spawned.unbound != 0 || !spawned.part_of.iter().any(|&i| body(i)) || !spawned.part_of.iter().any(|&i| a.parts[indices[i]].role == "head:head") {
        commands.entity(spawned.root).despawn();
        return None;
    }
    let mut idle = blend_player(&spawned, &skeleton);
    idle.layers[0] = Some(Layer { clip: Arc::new(bound), phase: 0.0, weight: 1.0 });
    let pose = skeleton.locals.clone();
    let height = (a.height * a.race_height) as f32;
    commands.entity(spawned.root).insert((Visibility::Hidden, Person { role, original, skeleton, height, idle, pose }));
    Some(())
}

// Positions are palm centres in table units. The shoe is on the dealer's left:
// Deck (6.08, -13.61) relative to Dealer_01 (4.14, 3.45) in the
// counter's axes (-Y, X). The card slides after the fingers release it.
// The palm sits behind the contact point: four table units of fingers.
const SHOE: Vec3 = Vec3::new(16.4, 5.6, 2.35);
const REST: Vec3 = Vec3::new(-6.0, 12.2, 2.0);

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Default)]
struct Motion {
    deal: f32,
    leaning: f32,
    contact: Option<Vec3>,
    grip: f32,
    turn: f32,
    flip: f32,
    sweep: f32,
    across: f32,
    reaction: f32,
    player_side: f32,
}

fn motion(shown: &[Shown], reveal: Option<f32>, discard: Option<f32>, paid: Option<f32>, now: f32) -> Motion {
    let mut m = Motion::default();
    // Split moves the second card to another slot, retaining its vector index.
    // It's already on the felt, not another card out of the shoe.
    for c in shown.iter().filter(|c| now >= c.since && !(c.seat == Seat::Hand(1) && c.index == 0)) {
        let t = now - c.since;
        // The arm returns for each card; the shoulders stay forward through
        // an uninterrupted run of cards, then settle back.
        m.leaning = m.leaning.max(smooth(t / PICKUP) * smooth((CARD_SECONDS + 0.25 - t) / 0.38));
        if t < DEAL_GAP {
            m.deal = smooth(t / PICKUP) * smooth((RELEASE - t) / 0.08);
            m.grip = smooth((t - 0.06) / 0.08) * smooth((0.25 - t) / 0.07);
        }
    }
    if let Some(t) = reveal {
        let age = now - t;
        m.flip = smooth(age / CATCH) * smooth((REVEAL_SECONDS + 0.24 - age) / 0.31);
        m.turn = smooth((age - CATCH) / 0.13) * smooth((REVEAL_SECONDS - age) / 0.09);
    }
    if let Some(t) = discard {
        let age = now - t;
        m.sweep = smooth(age / 0.27) * smooth((DISCARD_SECONDS - age) / 0.36);
        m.across = smooth((age - 0.3) / 0.68);
    }
    if let Some(t) = paid {
        let age = now - t;
        m.reaction = smooth(age / 0.38) * smooth((1.28 - age) / 0.7);
    }
    m
}

struct Pose {
    shoulders: Vec3,
    facing: Vec3,
    gaze: Vec3,
    palms: [Vec3; 2],
    roll: f32,
    grip: [f32; 2],
}

fn blocking(role: Role, t: f32, m: &Motion) -> Pose {
    let breath = (t * 1.6).sin() * 0.22;
    match role {
        Role::Dealer => {
            // Follow the trailing edge for the peel, not the flight. Keep
            // the other hand planted until it catches the hole card.
            let draw = m.contact.map_or(SHOE, |p| p + Vec3::new(-0.65, 3.65, 2.05));
            let give = Vec3::new(12.9, 12.2, 2.0).lerp(SHOE, m.leaning).lerp(draw, m.deal);
            let edge = Vec3::new(-0.5, 3.6, 2.05);
            let turned = edge - Vec3::X * 3.96;
            let catch = m.contact.map_or(turned, |p| p + edge);
            let flip = REST.lerp(catch, m.flip);
            let collect = Vec3::new(5.0, 0.7, 1.7).lerp(Vec3::new(15.0, 8.0, 2.0), m.across);
            let lean = (0.78 * m.leaning).max(m.flip).max(m.sweep * (1.0 - m.across));
            let watching = m.leaning.max(m.flip).max(m.sweep);
            // A short glance at the tray between hands, not a continuous
            // head oscillation. Lead the shoulders into the next reach.
            let glance = smooth(((t % 7.7) - 3.0) / 0.4) * smooth((4.3 - t % 7.7) / 0.5);
            let look = watching.max(0.6 * glance);
            Pose {
                shoulders: Vec3::new(3.45 + m.leaning - m.flip, 21.5 - 8.5 * lean, 13.3 + breath - 2.8 * lean),
                facing: Vec3::new(0.10 * (m.leaning - m.flip), -1.0, 0.0).normalize(),
                gaze: Vec3::new(0.65 * m.player_side * (1.0 - look) + 0.22 * m.leaning - 0.12 * m.flip, -1.0, -0.13 - 0.55 * look - 0.2 * m.reaction),
                palms: [give.lerp(collect, m.sweep), flip.lerp(Vec3::new(-2.0, 0.5, 2.4), m.sweep)],
                roll: 0.58 * m.turn,
                grip: [m.grip, m.flip * (1.0 - 0.8 * m.turn)],
            }
        }
        Role::Patron { side, inner } => {
            // Keep each pair of hands in its own lane. The adjacent
            // player's forearm crosses the near edge at an angle.
            let (x, y) = if inner { (7.5, -34.5) } else { (35.0, -11.5) };
            let facing = Vec3::new(-side * x, -y, 0.0).normalize();
            let across = facing.cross(Vec3::Z);
            // Stagger the shift in weight, then lift just the free hand.
            // The supporting hand stays put even while the shoulders move.
            let phase = t % 9.0;
            let shift = smooth((phase - 1.8) / 1.2) * smooth((6.3 - phase) / 1.5);
            let adjust = smooth((phase - 3.5) / 0.4) * smooth((4.7 - phase) / 0.6);
            let support = if inner { -side } else { side };
            let centre = Vec3::new(3.45 + x * side, y, 2.05) + facing * 10.5;
            let shoulders = centre - facing * (10.5 - shift - m.reaction)
                + across * (support * (0.45 + shift)) + Vec3::Z * (10.65 + breath - 0.4 * shift);
            let palm = |sign: f32| {
                let anchor = centre + across * sign * 3.4;
                if sign == support { anchor } else {
                    anchor - facing * (1.25 + adjust) + Vec3::Z * (0.24 + adjust * 0.9 + 0.7 * m.reaction)
                }
            };
            Pose {
                shoulders,
                facing,
                gaze: facing + across * (support * (0.24 - 0.5 * shift)) - Vec3::Z * (0.27 + 0.18 * m.leaning + 0.23 * m.flip - 0.19 * m.reaction),
                palms: [palm(-1.0), palm(1.0)],
                roll: 0.0,
                grip: if support > 0.0 { [adjust, 0.0] } else { [0.0, adjust] },
            }
        }
    }
}

// Map the skeleton's +Y forward, +Z up onto a direction in the stage.
fn facing(dir: Vec3) -> Quat {
    let right = dir.cross(Vec3::Z).normalize();
    Quat::from_mat3(&Mat3::from_cols(right, dir.normalize(), right.cross(dir).normalize()))
}

impl Person {
    fn node(&self, name: &str) -> Option<usize> {
        self.skeleton.by_name.get(name).copied()
    }

    fn at(&self, mut i: usize) -> Transform {
        let mut tr = self.pose[i];
        while let Some(p) = self.skeleton.parents[i] {
            tr = self.pose[p].mul_transform(tr);
            i = p;
        }
        tr
    }

    fn turn(&mut self, i: usize, rotation: Quat) -> Option<()> {
        let parent = self.at(self.skeleton.parents[i]?);
        self.pose[i].rotation = (parent.rotation.inverse() * rotation).normalize();
        Some(())
    }

    fn place(&mut self, scale: f32, t: f32, m: &Motion, scratch: &mut Vec<(usize, Transform)>) -> Option<()> {
        let layer = self.idle.layers[0].as_mut()?;
        let clip = &layer.clip.clip;
        layer.phase = (t * clip.frequency / clip.length().max(0.01)).fract();
        self.idle.sample(scratch);
        let p = blocking(self.role, t, m);
        for &(i, local) in scratch.iter() {
            let name = self.skeleton.names[i].as_deref().unwrap_or_default();
            // Discard the KF's prop grip, not the actor's bind pose.
            self.pose[i] = if name.contains(" Finger") || name.contains(" Thumb") {
                let grip = p.grip[usize::from(name.contains(" R "))];
                fingers(name, self.skeleton.locals[i], grip)
            } else if self.role == Role::Dealer && name.ends_with(" ForeTwist") {
                self.skeleton.locals[i]
            } else {
                local
            };
        }
        // Anchor on the sampled shoulders, not the KF's furniture offsets.
        // Keep real arm lengths: the parent's table scale cancels here.
        self.pose[0] = Transform::from_scale(Vec3::splat(self.height / scale));
        let left = self.at(self.node("Bip01 L UpperArm")?).translation;
        let right = self.at(self.node("Bip01 R UpperArm")?).translation;
        let axis = (right - left).with_z(0.0).try_normalize()?;
        let across = p.facing.cross(Vec3::Z);
        let turn = Quat::from_rotation_z(across.y.atan2(across.x) - axis.y.atan2(axis.x));
        self.pose[0].rotation = turn;
        if self.role == Role::Dealer {
            // Bend straight over the tray. A diagonal bend in the old
            // first-card frame lifted one shoulder and pushed its elbow out.
            let spine = self.node("Bip01 Spine")?;
            let bend = (21.5 - p.shoulders.y) / 8.5;
            let tilt = Quat::from_rotation_x(0.23 + 0.51 * bend);
            self.turn(spine, tilt * self.at(spine).rotation)?;
        }
        let middle = self.at(self.node("Bip01 L UpperArm")?).translation.lerp(self.at(self.node("Bip01 R UpperArm")?).translation, 0.5);
        self.pose[0].translation = p.shoulders - middle;
        let head = self.node("Bip01 Head")?;
        let bind = self.skeleton.bind_world[head].to_scale_rotation_translation().1;
        self.turn(head, facing(p.gaze) * bind)?;
        self.arm(false, p.facing, p.palms[0], 0.0)?;
        self.arm(true, p.facing, p.palms[1], p.roll)?;
        self.pose.iter().all(Transform::is_finite).then_some(())
    }

    fn arm(&mut self, right: bool, forward: Vec3, palm: Vec3, roll: f32) -> Option<()> {
        let (side, names) = if right {
            (1.0, ["Bip01 R UpperArm", "Bip01 R Forearm", "Bip01 R Hand", "Bip01 R Finger2", "Bip01 R Finger3", "Bip01 R Thumb1"])
        } else {
            (-1.0, ["Bip01 L UpperArm", "Bip01 L Forearm", "Bip01 L Hand", "Bip01 L Finger2", "Bip01 L Finger3", "Bip01 L Thumb1"])
        };
        let [Some(u), Some(f), Some(h), Some(a), Some(b), Some(thumb)] = names.map(|n| self.node(n)) else { return None };
        let (upper, fore, hand) = (self.at(u), self.at(f), self.at(h));
        let (s, e, w) = (upper.translation, fore.translation, hand.translation);
        if !(s.distance(e) > 0.01 && e.distance(w) > 0.01) {
            return None;
        }
        let outward = forward.cross(Vec3::Z) * side;
        let mut along = (forward - outward * 0.34).normalize();
        let knuckles = self.pose[a].translation.lerp(self.pose[b].translation, 0.5);
        let reach = knuckles.length() * hand.scale.x * 0.6;
        let pole = if self.role == Role::Dealer {
            outward * 0.38 - forward * 0.8 - Vec3::Z
        } else {
            outward - forward * 0.55 - Vec3::Z * 0.28
        };
        let solve = |direction: Vec3| crate::armwrestle_free_arm::solve(s, e, w, palm - direction * reach, pole);
        let (mut elbow, mut end) = solve(along);
        if self.role == Role::Dealer {
            // Aim along the forearm instead of forcing the same hand angle
            // at the tray, shoe and hole card. Re-solve around the palm so
            // turning the fingers doesn't move the point of contact.
            for _ in 0..3 {
                let fore = (end - elbow).normalize();
                let heading = fore.lerp(forward - outward * 0.22, 0.24).with_z(0.0).normalize_or(forward);
                along = (heading - Vec3::Z * 0.235).normalize();
                (elbow, end) = solve(along);
            }
        }
        let swing = Quat::from_rotation_arc((e - s).normalize(), (elbow - s).normalize());
        self.turn(u, swing * upper.rotation)?;
        if self.role == Role::Dealer {
            // The human hand points down local X, palm toward local Y.
            // Turn the cuff with the hand, leaving only the small bend
            // between the forearm and fingers for the wrist joint.
            let across = along.cross(Vec3::NEG_Z).normalize();
            let flat = Quat::from_mat3(&Mat3::from_cols(along, across.cross(along), across));
            let hand_turn = Quat::from_axis_angle(along, side * 0.24 + roll) * flat;
            let straight = hand_turn * self.skeleton.locals[h].rotation.inverse();
            let axis = straight * self.pose[h].translation.normalize();
            let cuff = Quat::from_rotation_arc(axis, (end - elbow).normalize()) * straight;
            self.turn(f, cuff)?;
            return self.turn(h, hand_turn);
        }
        let bend = Quat::from_rotation_arc(swing * (w - e).normalize(), (end - elbow).normalize());
        self.turn(f, bend * swing * fore.rotation)?;
        // Derive the palm normal separately for the mirrored hands.
        let axis = knuckles.try_normalize()?;
        let normal = self.pose[thumb].translation.cross(axis).try_normalize()? * side;
        let down = Quat::from_axis_angle(along, roll) * Vec3::NEG_Z;
        let basis = Mat3::from_cols(axis, normal.cross(axis), normal);
        let target = Mat3::from_cols(along, down.cross(along), down);
        self.turn(h, Quat::from_mat3(&(target * basis.transpose())))
    }
}

#[allow(clippy::too_many_arguments)]
fn animate(
    stage: Option<Res<TableStage>>,
    screen: Option<Res<BlackjackScreen>>,
    time: Option<AidTime>,
    mut people: Query<(&mut Person, &mut Visibility), Without<Mesh3d>>,
    mut transforms: Query<&mut Transform>,
    children: Query<&Children>,
    mut shapes: Query<&mut Visibility, With<Mesh3d>>,
    mut cast: ResMut<Cast>,
    mut scratch: Local<Vec<(usize, Transform)>>,
) {
    let session = live(stage.as_deref(), screen.as_deref());
    for (mut person, mut visibility) in &mut people {
        *visibility = Visibility::Hidden;
        let (Some(stage), Some(s), Some(clock)) = (stage.as_deref(), session, time.as_ref()) else { continue };
        let now = clock.elapsed_secs();
        let mut m = motion(&s.shown, s.reveal, s.discard.as_ref().map(|d| d.0), s.paid.map(|p| p.0), now);
        m.player_side = -stage.forward.dot(stage.counter.cross(Vec3::Y));
        m.contact = stage.contact;
        let offset = match person.role {
            Role::Dealer => 0.0,
            Role::Patron { side, inner } => 5.0 + side * 2.0 + if inner { 1.7 } else { 0.0 },
        };
        if person.place(stage.scale, now - s.opened + offset, &m, &mut scratch).is_none() {
            continue;
        }
        if !person.idle.nodes.iter().zip(&person.pose).all(|(&e, &pose)| {
            let Ok(mut tr) = transforms.get_mut(e) else { return false };
            *tr = pose;
            true
        }) {
            continue;
        }
        if let Some(actor) = person.original {
            if !children.contains(actor) {
                continue;
            }
            for e in children.iter_descendants(actor) {
                if let Ok(mut v) = shapes.get_mut(e) {
                    cast.masked.push((e, *v));
                    *v = Visibility::Hidden;
                }
            }
        }
        *visibility = Visibility::Inherited;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fnv_game::blackjack::Card;

    #[test]
    fn only_the_assigned_dealer_and_casino_gamblers() {
        assert_eq!(assigned(0x119E6A), Some(0x11A4EC));
        assert_eq!(assigned(0x1711A5), None);
        assert_eq!(stand_in(0x144C42), Some(0x161508));
        assert_eq!(stand_in(0), None);
        assert!(gambler("VFSAtomicWranglerGambler"));
        assert!(gambler("VTopsGamblerCFg"));
        for name in ["VWranglerDealer2", "VFSHighTimesDealer", "VStreetDeadGambler01", "Boone", "VMS18WhiteGlovePitBoss"] {
            assert!(!gambler(name));
        }
    }

    #[test]
    fn two_gamblers_on_the_far_side_take_distinct_stools() {
        let mut world = World::new();
        let [a, b, c] = [(); 3].map(|_| world.spawn_empty().id());
        for (side, far, near) in [(-0.9, 2, 1), (0.9, 1, 2)] {
            let mut seats = [None; 4];
            reserve(&mut seats, far, side, a, 20.0);
            reserve(&mut seats, far, side, b, 10.0);
            reserve(&mut seats, near, side, c, 8.0);
            assert_eq!(seats[far], Some((b, 10.0)));
            assert_eq!(seats[3], Some((a, 20.0)));
            assert_eq!(seats[near], Some((c, 8.0)));
        }
    }

    #[test]
    fn a_split_and_future_cards_do_not_start_a_deal() {
        let card = |seat, since| Shown { seat, index: 0, since, card: Card(0) };
        let cards = [card(Seat::Hand(1), 1.0), card(Seat::Dealer, 1.0 + DEAL_GAP)];
        let sample = |now| motion(&cards, Some(2.0), Some(3.0), Some(2.5), now);
        let early = sample(1.2);
        assert_eq!(early.deal + early.flip + early.sweep + early.reaction, 0.0);
        assert!(sample(1.0 + DEAL_GAP + 0.21).deal > 0.97);
        assert!(sample(2.0 + REVEAL_SECONDS * 0.5).flip > 0.99);
        assert!(sample(2.9).reaction > 0.99);
        assert!(sample(3.6).sweep > 0.99);
        assert!(sample(3.0 + DISCARD_SECONDS).sweep < 1e-5);
    }

    #[test]
    fn fingers_drive_the_pickup_but_do_not_chase_the_flying_card() {
        let cards = [Shown { seat: Seat::Hand(0), index: 0, since: 0.0, card: Card(0) }];
        let pose = |age, point| {
            let mut m = motion(&cards, None, None, None, age);
            m.contact = Some(point);
            blocking(Role::Dealer, age, &m)
        };
        let a = Vec3::new(16.0, 1.0, 0.4);
        let b = a - Vec3::X * 2.0;
        let pickup = pose(PICKUP, a);
        assert!(pickup.grip[0] > 0.99 && pickup.grip[1] == 0.0);
        assert!((pickup.palms[0] - pose(PICKUP, b).palms[0]).abs_diff_eq(a - b, 1e-4));
        assert_eq!(pose(RELEASE, a).palms, pose(RELEASE, b).palms);
        assert_eq!(pose(RELEASE, a).grip, [0.0; 2]);
        assert_eq!(pose(DEAL_GAP, a).palms[0], SHOE);
    }

    #[test]
    fn patrons_shift_against_one_planted_hand() {
        for side in [-1.0, 1.0] {
            for inner in [true, false] {
                let at = |t| blocking(Role::Patron { side, inner }, t, &Motion::default());
                let (a, b) = (at(0.0), at(4.0));
                assert!(a.shoulders.distance(b.shoulders) > 1.0);
                assert_ne!(a.palms[0] == b.palms[0], a.palms[1] == b.palms[1]);
            }
        }
    }

    #[test]
    fn dealer_stays_centred_at_the_tray_without_lunging_sideways() {
        let idle = blocking(Role::Dealer, 0.0, &Motion::default());
        let deal = blocking(Role::Dealer, 0.0, &Motion { leaning: 1.0, deal: 1.0, ..default() });
        let flip = blocking(Role::Dealer, 0.0, &Motion { flip: 1.0, ..default() });
        for p in [idle, deal, flip] {
            // The tray and both resting palms are centred 3.45 across
            // from the hole card, regardless of which chair is occupied.
            assert!((p.shoulders.x - 3.45).abs() < 1.6, "dealer off centre: {:?}", p.shoulders);
            assert!(p.shoulders.z >= 10.0);
        }
    }

    #[test]
    fn dealer_keeps_the_wrist_in_line_at_rest_and_through_the_deal_and_flip() {
        // Human upper arm / forearm / knuckles from the local skeleton.nif;
        // CardTable01's long edge divided by the menu table's is about 2.36.
        let scale = 2.36;
        let deal = Motion { deal: 1.0, leaning: 1.0, contact: Some(Vec3::new(12.0, 0.0, 0.6)), ..default() };
        let flip = Motion { flip: 1.0, turn: 1.0, contact: Some(Vec3::new(-3.9, 0.0, 1.6)), ..default() };
        let shoe = Motion { leaning: 1.0, ..default() };
        for (right, motion) in [(false, deal), (false, shoe), (true, flip), (false, Motion::default()), (true, Motion::default())] {
            let p = blocking(Role::Dealer, 0.0, &motion);
            let side = if right { 1.0 } else { -1.0 };
            let shoulder = p.shoulders - Vec3::X * side * 5.8;
            let arm = ["UpperArm", "Forearm", "Hand", "Finger2", "Finger3", "Thumb1"];
            let letter = if right { "R" } else { "L" };
            let mut skeleton = PreparedSkeleton::default();
            for (i, bone) in arm.iter().enumerate() {
                skeleton.by_name.insert(format!("Bip01 {letter} {bone}"), i + 1);
            }
            skeleton.parents = vec![None, Some(0), Some(1), Some(2), Some(3), Some(3), Some(3)];
            let pose = vec![
                Transform::from_scale(Vec3::splat(1.0 / scale)),
                Transform::from_translation(shoulder * scale),
                Transform::from_xyz(17.36, 0.0, 0.0),
                Transform::from_xyz(18.13, 0.0, 0.0),
                Transform::from_xyz(7.0, 0.0, 0.8),
                Transform::from_xyz(7.0, 0.0, -0.8),
                Transform::from_xyz(0.5, 0.0, side * 1.5),
            ];
            skeleton.locals = pose.clone();
            let mut person = Person {
                role: Role::Dealer, original: None, skeleton: Arc::new(skeleton), height: 1.0,
                idle: BlendPlayer::new(Vec::new(), Arc::new(Vec::new())), pose,
            };
            let target = p.palms[right as usize];
            person.arm(right, p.facing, target, p.roll).unwrap();
            let wrist = person.at(3);
            let forearm = (wrist.translation - person.at(2).translation).normalize();
            let bend = forearm.angle_between(wrist.rotation * Vec3::X).to_degrees();
            assert!(bend < 30.0, "wrist bends {bend} degrees at {target:?}");
            let error = wrist.transform_point(Vec3::X * 4.2).distance(target);
            if target == SHOE {
                assert!(error < 0.75, "must reach the near edge of the shoe: {error}");
            } else {
                assert!(error < 0.01, "missed palm centre {target:?} by {error}");
            }
            assert!((shoulder.distance(person.at(2).translation) * scale - 17.36).abs() < 0.01);
            assert!((person.at(2).translation.distance(wrist.translation) * scale - 18.13).abs() < 0.01);
        }
    }

    #[test]
    fn losing_the_session_restores_the_mesh_and_removes_the_whole_cast() {
        let mut app = App::new();
        app.add_plugins(BlackjackPeoplePlugin);
        let shape = app.world_mut().spawn((Mesh3d::default(), Visibility::Hidden)).id();
        let root = app.world_mut().spawn_empty().id();
        let child = app.world_mut().spawn(ChildOf(root)).id();
        app.world_mut().resource_mut::<Cast>().table = Some((FormId(1), 0.0, root));
        let gone = app.world_mut().spawn_empty().id();
        app.world_mut().despawn(gone);
        app.world_mut().resource_mut::<Cast>().masked.extend([(gone, Visibility::Inherited), (shape, Visibility::Visible)]);
        app.update();
        assert_eq!(app.world().get::<Visibility>(shape), Some(&Visibility::Visible));
        assert!(app.world().resource::<Cast>().masked.is_empty());
        assert!(app.world().get_entity(child).is_err());
        assert!(app.world().get_entity(root).is_err());
    }
}
