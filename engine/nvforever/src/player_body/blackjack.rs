//! Borrow the clothed world rig for one render frame. `build` assembles it even in
//! first person (normally just for the shadow). The seat has its own clip sampler,
//! not a layer on either gameplay animator: no root motion, text keys or script pose.

use super::*;
use crate::blackjack_view::{fingers, TableStage};
use fnv_game::blackjack::{Action, Seat};
use nvf_assets::bone_overrides::BoneOverrideSystems;
use nvf_play::blackjack::{presentation::Presentation, BlackjackInput, BlackjackScreen, CARD_SECONDS};
use nvf_play::pause::AidTime;

pub(super) fn install(app: &mut App) {
    // After scripts have recorded the live pose. Undo before even the PreUpdate
    // restoration of mod bone overrides, including on exit and on rig replacement.
    app.init_resource::<Borrowed>()
        .add_systems(First, restore)
        .add_systems(PostUpdate, draw.after(BoneOverrideSystems::Apply).after(follow_script_nodes)
            .before(bevy::transform::TransformSystems::Propagate).before(VisibilitySystems::VisibilityPropagate));
}

#[derive(Resource, Default)]
struct Borrowed {
    pose: Vec<(Entity, Transform)>,
    layers: Vec<(Entity, RenderLayers)>,
    hidden: Vec<(Entity, Visibility)>,
}

fn restore(mut saved: ResMut<Borrowed>, mut transforms: Query<&mut Transform>, mut layers: Query<&mut RenderLayers>, mut visibility: Query<&mut Visibility>) {
    for (e, t) in saved.pose.drain(..) {
        if let Ok(mut current) = transforms.get_mut(e) {
            *current = t;
        }
    }
    for (e, l) in saved.layers.drain(..) {
        if let Ok(mut current) = layers.get_mut(e) {
            *current = l;
        }
    }
    for (e, v) in saved.hidden.drain(..) {
        if let Ok(mut current) = visibility.get_mut(e) {
            *current = v;
        }
    }
}

const CHAIR: &str = r"meshes\characters\_male\idleanims\dynamicidle_chairsit.kf";

#[allow(clippy::too_many_arguments)]
fn draw(
    stage: Option<Res<TableStage>>, view: Option<Res<Presentation>>, screen: Option<Res<BlackjackScreen>>, time: Option<AidTime>,
    state: Option<Res<PlayerBody>>, data: Option<Res<nvf_assets::GameData>>, mut seat: Local<Option<Animator>>,
    mut saved: ResMut<Borrowed>, mut transforms: Query<&mut Transform>, mut layers: Query<&mut RenderLayers>, mut visibility: Query<&mut Visibility>,
) {
    let Some(stage) = stage.as_deref().filter(|s| s.active) else {
        *seat = None;
        return;
    };
    let Some(body) = state.as_deref().and_then(|s| s.body.as_ref()) else { return };
    let Some(s) = screen.as_deref().and_then(|s| s.0.as_ref()) else { return };
    let (Some(view), Some(time), Some(data)) = (view, time, data) else { return };
    let rig = &body.third;
    let mut hide = |e| {
        if let Ok(mut v) = visibility.get_mut(e) {
            if *v != Visibility::Hidden {
                saved.hidden.push((e, *v));
                *v = Visibility::Hidden;
            }
        }
    };
    if let Some(first) = &body.first {
        hide(first.root);
    }
    for p in &rig.weapon_parts {
        hide(p.entity); // including the shapes attached independently to other bones
    }
    if seat.as_ref().is_none_or(|a| a.nodes.first() != Some(&rig.root)) {
        let mut a = Animator::new(rig.animator.skel.clone(), rig.animator.nodes.clone(), Some("Bip01"));
        match nvf_assets::actor::read_game_clip(&data, CHAIR) {
            Ok(clip) => { a.want(&Arc::new(clip), TAG_FURNITURE, 1.0, Mode::Loop, 0.0); }
            Err(e) => warn!("blackjack: no seated player idle ({e})"),
        }
        *seat = Some(a);
    }
    let a = seat.as_mut().unwrap();
    let now = time.elapsed_secs();
    let collect = s.discard.as_ref().map(|(t, _)| *t);
    let mut action = gesture(now, view.gesture, collect);
    // The stake returns to the left rail before the cards are cleared.
    if let Some((paid, _)) = s.paid.filter(|(_, chips)| *chips > 0) {
        let t = (now - paid - 0.22) / 0.74;
        action[0] += Vec3::new(1.3, 3.2 - 5.0 * t, 1.0) * pulse(t);
    }
    let glance = s.shown.iter().rev().find(|c| c.since <= now && matches!(c.seat, Seat::Hand(_)))
        .map_or(0.0, |c| pulse((now - c.since) / (2.0 * CARD_SECONDS)));
    let Some(root) = seated(a, stage, body.scale, now - s.opened, view.look, glance, action) else {
        hide(rig.root); // a missing idle or incompatible skeleton must not leave a standing body
        return;
    };
    let outside = rig.head.is_some_and(|h| {
        let head = root.transform_point(a.model_space(h).transform_point3(rig.eye_local));
        stage.eye.distance(nvf_play::space::to_bevy(head.to_array())) > 14.0 * body.scale
    });
    let shoulder = view.third_person && outside;
    for d in &rig.drawn {
        if let Ok(mut layer) = layers.get_mut(d.entity) {
            let want = Seen::layer(shoulder || (d.arm && !d.head));
            if *layer != want {
                saved.layers.push((d.entity, std::mem::replace(&mut *layer, want)));
            }
        }
    }
    a.locals[0] = root;
    for (&e, &pose) in a.nodes.iter().zip(&a.locals) {
        if let Ok(mut t) = transforms.get_mut(e) {
            if *t != pose {
                saved.pose.push((e, std::mem::replace(&mut *t, pose)));
            }
        }
    }
}

/// Wrist offsets in table units: right, towards dealer, up. The envelope starts
/// and ends at rest, independent of frame rate and of the paused simulation clock.
fn pulse(t: f32) -> f32 {
    if (0.0..1.0).contains(&t) { (std::f32::consts::PI * t).sin().powi(2) } else { 0.0 }
}

fn gesture(now: f32, input: Option<(f32, BlackjackInput)>, collect: Option<f32>) -> [Vec3; 2] {
    use BlackjackInput::*;
    let still = Vec3::ZERO;
    if let Some(at) = collect.filter(|t| input.is_none_or(|(start, _)| start < *t)) {
        let t = (now - at) / 0.9;
        // Draw back from the spread as the cards sweep away.
        return [still, Vec3::new(-2.8 + 4.0 * t, 2.0 - 5.0 * t, 1.3) * pulse(t)];
    }
    let Some((at, command)) = input else { return [still; 2] };
    let dt = now - at;
    match command {
        Bet { .. } | MaxBet | SetBet(_) => [Vec3::new(0.9, 1.3, 0.5) * pulse(dt / 0.4), still],
        Deal => {
            // Push from behind the stack, open the hand, then lift on
            // the way back. The stake slides on without the fingers.
            let push = pulse(dt / 0.55);
            [Vec3::new(1.4 * push, 2.7 * push, 0.85 * pulse((dt - 0.21) / 0.38)), still]
        }
        Play(Action::Hit) => {
            let reach = pulse(dt / 0.58);
            let tap = pulse((dt - 0.17) / 0.24);
            [still, Vec3::new(-1.8 * reach, 1.7 * reach, 1.8 * (reach - tap))]
        }
        Play(Action::Stay) => {
            let t = dt / 0.76;
            [still, Vec3::new((t - 0.5) * 21.0 - 1.2, 1.2, 1.5) * pulse(t)]
        }
        Play(Action::Double) => [Vec3::new(2.1, 3.0, 1.6) * pulse(dt / 0.72), still],
        Play(Action::Split) => {
            let t = dt / 0.82;
            let right = Vec3::new(12.0 * (t - 0.55), 1.6, 1.4) * pulse(t);
            [right.with_x(-right.x), right]
        }
        _ => [still; 2],
    }
}

/// Pose in the actor's Z-up model space. The world root already does game → Bevy.
/// Anchor on the shoulders, not the feet: the idle and the player's stature can
/// change the seat height, but the wrists still come to rest beside the cards.
fn seated(a: &mut Animator, stage: &TableStage, scale: f32, elapsed: f32, look: Vec2, glance: f32, action: [Vec3; 2]) -> Option<Transform> {
    let l = a.layers.first_mut()?;
    l.time = elapsed * l.clip.frequency;
    a.pose();
    let index = |n: &str| a.skel.by_name.get(n).copied();
    let left = [index("Bip01 L UpperArm")?, index("Bip01 L Forearm")?, index("Bip01 L Hand")?];
    let right = [index("Bip01 R UpperArm")?, index("Bip01 R Forearm")?, index("Bip01 R Hand")?];
    let shoulder = |i| Vec3::from(a.model_space(i).translation);
    let middle = shoulder(left[0]).lerp(shoulder(right[0]), 0.5);
    // Lean from the waist over the fixed seat, leaving some bend in the elbow
    // even at the far end of the push. The resting hand stays planted.
    if let Some(spine) = index("Bip01 Spine") {
        let parent = a.model_space(a.skel.parents[spine]?).to_scale_rotation_translation().1;
        let lean = Quat::from_rotation_x(-0.025 * action[0].y.max(action[1].y).max(0.0));
        a.locals[spine].rotation = (parent.inverse() * lean * parent * a.locals[spine].rotation).normalize();
    }
    if let Some(neck) = index("Bip01 Neck") {
        let parent = a.model_space(a.skel.parents[neck]?).to_scale_rotation_translation().1;
        let nod = Quat::from_rotation_z(-0.25 * look.x) * Quat::from_rotation_x(0.18 * look.y - 0.15 - 0.16 * glance);
        a.locals[neck].rotation = (parent.inverse() * nod * parent * a.locals[neck].rotation).normalize();
    }
    // The chip hand pinches on the push. On a tap the other fingers
    // curl out of the way of the index; a high, flat wave stays open.
    let mut grips = action.map(|v| ((v.y - v.z) * 0.55).clamp(0.0, 1.0));
    // A small, occasional finger flex while waiting. Never disturb
    // the planted wrists or add a second signal during a decision.
    if action == [Vec3::ZERO; 2] {
        grips = [0.26 * pulse((elapsed % 9.0 - 5.8) / 1.25), 0.18 * pulse((elapsed % 7.3 - 2.4) / 1.0)];
    }
    for (i, name) in a.skel.names.iter().enumerate() {
        let name = name.as_deref().unwrap_or_default();
        if name.contains(" Finger") || name.contains(" Thumb") {
            a.locals[i] = fingers(name, a.skel.locals[i], grips[usize::from(name.contains(" R "))]);
        }
    }
    let units = stage.scale / scale;
    // A chair is sized for the actor, not the menu's felt. A tall table scale
    // used to pull both knees through the rail. Keep the legs under it even
    // for an idle that normally rests the feet on a stool's foot bar.
    for thigh in ["Bip01 L Thigh", "Bip01 R Thigh"] {
        if let Some(i) = index(thigh) {
            let parent = a.model_space(a.skel.parents[i]?).to_scale_rotation_translation().1;
            a.locals[i].rotation = (parent.inverse() * Quat::from_rotation_x(-0.48) * parent * a.locals[i].rotation).normalize();
        }
    }
    let seat = Vec3::new(0.0, -15.5 * units, 22.0);
    for ((bones, side), offset) in [(left, -1.0), (right, 1.0)].into_iter().zip(action) {
        // The heel of the hand crosses the raised rail. Its height scales
        // with the table; the space needed for the palm scales with the rig.
        let wrist = (Vec3::new(side * 9.1, -6.4, 1.22) + offset) * units + Vec3::Z * 3.8;
        reach(a, bones, middle + wrist - seat, side, offset)?;
    }
    let game = |p| Vec3::from_array(nvf_play::space::to_game(p));
    let rotation = Quat::from_mat3(&Mat3::from_cols(game(stage.right), game(stage.forward), Vec3::Z)).normalize();
    Some(Transform {
        translation: game(stage.player) + rotation * ((seat - middle) * scale),
        rotation,
        scale: Vec3::splat(scale),
    })
}

fn reach(a: &mut Animator, [upper, fore, hand]: [usize; 3], target: Vec3, side: f32, offset: Vec3) -> Option<()> {
    let (_, shoulder, s) = a.model_space(upper).to_scale_rotation_translation();
    let (_, elbow, e) = a.model_space(fore).to_scale_rotation_translation();
    let h = Vec3::from(a.model_space(hand).translation);
    if s.distance(e) < 0.01 || e.distance(h) < 0.01 { return None }
    let pole = Vec3::new(side, -0.6, -0.4);
    let (bent, wrist) = crate::armwrestle_free_arm::solve(s, e, h, target, pole);
    let swing = Quat::from_rotation_arc((e - s).normalize(), (bent - s).normalize());
    let bend = Quat::from_rotation_arc(swing * (h - e).normalize(), (wrist - bent).normalize());
    let parent = shoulder * a.locals[upper].rotation.inverse();
    let arm = swing * shoulder;
    let forearm = bend * swing * elbow;
    // Human skeleton: +X along the fingers, +Y into the palm, thumbs on opposite
    // sides of local Z. Turn both hands inwards a little, palms down.
    // Rest the wrist on the lip and angle the fingers down toward the felt.
    // Lead a lateral signal with the fingertips. Flatten on the return,
    // keeping the existing clearance when the hand rests on the rim.
    let along = Vec3::new(-0.48 * side + 0.09 * offset.x, 1.0, -0.31 + 0.12 * offset.z).normalize();
    let across = along.cross(Vec3::NEG_Z).normalize();
    // Roll each hand onto its little-finger edge. A flat palm points the
    // tip of the open thumb into the lip even when the wrist clears it.
    let flat = Quat::from_axis_angle(along, side * 0.28) * Quat::from_mat3(&Mat3::from_cols(along, across.cross(along), across));
    a.locals[upper].rotation = (parent.inverse() * arm).normalize();
    a.locals[fore].rotation = (arm.inverse() * forearm).normalize();
    a.locals[hand].rotation = (forearm.inverse() * flat).normalize();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_hand_pushes_the_bet_and_the_other_taps_or_waves() {
        let play = |action, dt| gesture(dt, Some((0.0, BlackjackInput::Play(action))), None);
        let [bet, rest] = gesture(0.25, Some((0.0, BlackjackInput::Deal)), None);
        assert!(bet.y > 0.0 && rest == Vec3::ZERO);
        assert!(play(Action::Double, 0.36)[0].y > bet.y);
        assert!(play(Action::Hit, 0.17)[1].z > play(Action::Hit, 0.29)[1].z);
        assert!(play(Action::Stay, 0.24)[1].x < 0.0 && play(Action::Stay, 0.52)[1].x > 0.0);
        let [l, r] = play(Action::Split, 0.56);
        assert!(l.x < 0.0 && r.x > 0.0);
        let collect = |t| gesture(t, Some((1.0, BlackjackInput::Deal)), Some(3.0));
        assert!(collect(3.55)[1].y < 0.0);
        assert_eq!(collect(4.0), [Vec3::ZERO; 2]);
    }

    #[test]
    fn both_palms_face_the_felt_and_reach_beside_the_cards_on_a_turned_table() {
        let names = ["Root", "Bip01 L UpperArm", "Bip01 L Forearm", "Bip01 L Hand", "Bip01 R UpperArm", "Bip01 R Forearm", "Bip01 R Hand"];
        let skel = PreparedSkeleton {
            names: names.map(|n| Some(n.to_string())).to_vec(),
            by_name: names.iter().enumerate().map(|(i, n)| (n.to_string(), i)).collect(),
            parents: vec![None, Some(0), Some(1), Some(2), Some(0), Some(4), Some(5)],
            locals: vec![Transform::IDENTITY, Transform::from_xyz(-14.0, 0.0, 100.0), Transform::from_xyz(-17.36, 0.0, 0.0), Transform::from_xyz(-18.13, 0.0, 0.0),
                Transform::from_xyz(14.0, 0.0, 100.0), Transform::from_xyz(17.36, 0.0, 0.0), Transform::from_xyz(18.13, 0.0, 0.0)],
            ..default()
        };
        let mut a = Animator::new(Arc::new(skel), vec![Entity::PLACEHOLDER; names.len()], None);
        let stage = TableStage { active: true, player: Vec3::new(125.0, 30.0, -65.0), right: Vec3::Z, forward: Vec3::X, scale: 2.36, ..default() };
        let pose = |a: &mut Animator| seated(a, &stage, 1.0, 1.0, Vec2::ZERO, 0.0, [Vec3::ZERO; 2]);
        assert!(pose(&mut a).is_none(), "missing idle cannot show a bind pose");
        a.want(&Arc::new(Clip::from_controllers(vec![], vec![], vec![])), TAG_FURNITURE, 1.0, Mode::Loop, 0.0);
        let root = pose(&mut a).unwrap();
        for (hand, side) in [(3, -1.0), (6, 1.0)] {
            let (_, turn, wrist) = a.model_space(hand).to_scale_rotation_translation();
            let at = nvf_play::space::to_bevy(root.transform_point(wrist).to_array());
            // A wrist on the rim must clear the highest rail (1.36 vs the
            // first card's 0.159), even where the thumb reaches below it.
            let skin = at.y - 3.2;
            let rim = stage.player.y + (1.36 - 0.159) * stage.scale;
            assert!(skin >= rim, "palm penetrates the rail by {}", rim - skin);
            let want = stage.player + (stage.right * (side * 9.1) - stage.forward * 6.4) * stage.scale + Vec3::Y * (3.8 + 1.22 * stage.scale);
            assert!(at.abs_diff_eq(want, 1e-3), "{at:?} vs {want:?}");
            assert!((turn * Vec3::Y).z < -0.9);
            // A spread thumb can extend five units below the hand bone.
            let thumb = at + turn * Vec3::new(8.0, 5.0, side * 5.0);
            assert!(thumb.y > stage.player.y + 0.7, "thumb caught on the inner trim");
            assert!((turn * Vec3::X).z < -0.2, "fingers should slope toward the felt");
        }
        let tap = gesture(0.29, Some((0.0, BlackjackInput::Play(Action::Hit))), None);
        let root = seated(&mut a, &stage, 1.0, 1.29, Vec2::ZERO, 0.0, tap).unwrap();
        assert_eq!(root.scale, Vec3::ONE);
        let wrist = root.transform_point(a.model_space(6).translation.into());
        let at = nvf_play::space::to_bevy(wrist.to_array());
        let want = stage.player + (stage.right * 7.3 - stage.forward * 4.7) * stage.scale + Vec3::Y * (3.8 + 1.22 * stage.scale);
        assert!(at.abs_diff_eq(want, 1e-3), "the tap must reach across the rail: {at:?} vs {want:?}");
    }

    #[test]
    fn exit_restores_the_exact_pose_layers_and_visibility_even_without_a_live_rig() {
        let mut app = App::new();
        install(&mut app);
        let e = app.world_mut().spawn((Transform::IDENTITY, Seen::layer(true), Visibility::Hidden)).id();
        let old = Transform::from_xyz(6.0, 7.0, 8.0);
        let mut saved = app.world_mut().resource_mut::<Borrowed>();
        saved.pose.push((e, old));
        saved.layers.push((e, Seen::layer(false)));
        saved.hidden.push((e, Visibility::Inherited));
        app.update();
        assert_eq!(app.world().get::<Transform>(e), Some(&old));
        assert_eq!(app.world().get::<RenderLayers>(e), Some(&Seen::layer(false)));
        assert_eq!(app.world().get::<Visibility>(e), Some(&Visibility::Inherited));
        app.world_mut().entity_mut(e).insert(Transform::IDENTITY);
        app.update();
        assert_eq!(app.world().get::<Transform>(e), Some(&Transform::IDENTITY));
    }
}
