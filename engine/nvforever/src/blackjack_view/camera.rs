//! The fitted tabletop in world space, shared with the performers. Camera motion is
//! driven by the visible deal, not the table's (already settled) simulation phase.

use super::{Drawn, Presentation, Session};
use bevy::math::Affine3A;
use bevy::prelude::*;
use fnv_game::blackjack::Seat;

#[derive(Resource, Default, Clone, Copy)]
pub struct TableStage {
    pub active: bool,
    /// The table actually fitted, not a coincident furniture marker.
    pub table: Option<fnv_sim::FormId>,
    /// First card centres in Bevy world space. The dealer's is the face-down spot.
    pub player: Vec3,
    pub dealer: Vec3,
    pub right: Vec3,
    pub forward: Vec3,
    /// Table-local +X points at the dealer's straight rail from every stool.
    pub counter: Vec3,
    /// World units per unit of the menu models.
    pub scale: f32,
    pub eye: Vec3,
    /// Centre of the card under the dealer's fingers, in counter axes.
    /// Only populated while picking up or turning a card.
    pub contact: Option<Vec3>,
}

impl TableStage {
    pub(super) fn fitted(a: Affine3A, player: Vec3, dealer: Vec3) -> Self {
        let to = |v: Vec3| nvf_play::space::to_bevy(a.transform_point3(v).to_array());
        let (player, dealer) = (to(player), to(dealer));
        let forward = ((dealer - player) * Vec3::new(1.0, 0.0, 1.0)).normalize_or(Vec3::X);
        let right = forward.cross(Vec3::Y);
        let scale = a.matrix3.x_axis.length();
        info!("blackjack stage: player={player:?} dealer={dealer:?} forward={forward:?} right={right:?} scale={scale:.4}");
        let counter = nvf_play::space::to_bevy(a.transform_vector3(Vec3::X).to_array()).normalize_or(forward);
        Self { active: true, table: None, player, dealer, right, forward, counter, scale, eye: Vec3::ZERO, contact: None }
    }

    fn offset(&self, right: f32, forward: f32, up: f32) -> Vec3 {
        (self.right * right + self.forward * forward + Vec3::Y * up) * self.scale
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shot {
    Wide,
    Play,
    Reveal,
    Pay,
    Inspect(Seat),
}

impl Shot {
    fn select(view: &Presentation, s: &Session, now: f32) -> Self {
        if view.focus < 0 {
            Self::Inspect(Seat::Hand(s.table.active.min(1)))
        } else if view.focus > 0 {
            Self::Inspect(Seat::Dealer)
        } else if !s.shown.iter().any(|c| now >= c.since) {
            Self::Wide
        } else if s.paid.is_some_and(|(t, _)| now >= t) {
            Self::Pay
        } else if s.reveal.is_some_and(|t| now >= t) {
            Self::Reveal
        } else {
            Self::Play
        }
    }

    /// Eye and aim relative to the player's cards, in table units. On the wide
    /// shoulder shot the head is left of the felt and the dealer has headroom.
    fn frame(self, stage: &TableStage, view: &Presentation, centre: Vec3) -> (Transform, f32) {
        let at = |r, f, h| stage.player + stage.offset(r, f, h);
        let (eye, aim, fov) = match (self, view.third_person) {
            (Self::Inspect(_), _) => (centre + stage.offset(0.0, -4.0, 17.0), centre, 40.0),
            (Self::Wide, true) => (at(16.0, -26.0, 34.0), at(1.0, 8.0, 13.0), 56.0),
            (Self::Wide, false) => (at(0.0, -14.0, 21.0), at(0.0, 9.0, 9.0), 69.0),
            (_, true) => (at(15.0, -25.0, 33.0), at(1.0, 6.0, 4.0), 47.0),
            (_, false) => (at(0.0, -12.0, 20.0), at(0.0, 5.0, 0.0), 51.0),
        };
        let aim = match self {
            Self::Reveal => aim + stage.offset(0.0, 4.0, 0.0),
            Self::Pay => aim + stage.offset(-2.5, 0.0, 0.0),
            Self::Play => aim + stage.right * (centre - stage.player).dot(stage.right) * 0.5,
            _ => aim,
        };
        let mut camera = Transform::from_translation(eye).looking_at(aim, Vec3::Y);
        let look = view.look * if matches!(self, Self::Inspect(_)) { 0.12 } else { 0.45 };
        camera.rotate_y(-look.x);
        camera.rotate_local_x(look.y);
        (camera, fov)
    }
}

pub(super) struct Framing {
    shot: Shot,
    shoulder: bool,
    camera: Transform,
    fov: f32,
}

/// The active fan, including the second hand after a split. Only follow cards
/// already out of the shoe; future dealer hits mustn't give themselves away.
fn centre(drawn: &Drawn, s: &Session, seat: Seat, now: f32) -> Vec3 {
    let model = &drawn.models[super::model_of(seat)];
    let last = s.shown.iter().filter(|c| c.seat == seat && now >= c.since).map(|c| c.index).max().unwrap_or(0).min(6);
    let delta = model.cards[0].landing.lerp(model.cards[last].landing, 0.5) - drawn.player_spot;
    let forward = drawn.across.cross(Vec3::Z);
    drawn.stage.player + drawn.stage.offset(-delta.dot(drawn.across), delta.dot(forward), delta.z)
}

pub(super) fn follow(drawn: &mut Drawn, s: &Session, view: &Presentation, now: f32, dt: f32) -> (Transform, f32) {
    let shot = Shot::select(view, s, now);
    let seat = if let Shot::Inspect(seat) = shot { seat } else { Seat::Hand(s.table.active.min(1)) };
    let (mut camera, mut fov) = shot.frame(&drawn.stage, view, centre(drawn, s, seat, now));
    // Ease down into the chair and rise on exit without moving the real player.
    let lift = (1.0 - (now - s.opened) / 0.65).clamp(0.0, 1.0).powi(2).max(1.0 - s.fade(now));
    camera.translation += Vec3::Y * (lift * 5.0 * drawn.stage.scale);
    camera.rotate_local_x(-0.08 * lift);
    let shoulder = view.third_person;
    let previous = drawn.framing.as_ref().filter(|p| p.shoulder == shoulder);
    if previous.is_none_or(|p| p.shot != shot) {
        info!("blackjack stage: shoulder={shoulder} shot={shot:?} target eye={:?} fov={fov}", camera.translation);
    }
    // Cut when changing seats: interpolating through the player's head would show
    // the inside of the avatar. Ease between all framings within a seat.
    if let Some(p) = previous {
        let weight = 1.0 - (-10.0 * dt).exp();
        camera.translation = p.camera.translation.lerp(camera.translation, weight);
        camera.rotation = p.camera.rotation.slerp(camera.rotation, weight);
        fov = p.fov + (fov - p.fov) * weight;
    }
    drawn.framing = Some(Framing { shot, shoulder, camera, fov });
    drawn.stage.eye = camera.translation;
    (camera, fov)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_game_or_open_menu_leaves_the_stage_inactive() {
        let mut app = App::new();
        app.add_plugins(crate::blackjack_view::BlackjackViewPlugin);
        app.update();
        assert!(!app.world().resource::<TableStage>().active);
    }

    #[test]
    fn fitted_spots_follow_the_rotated_table_not_world_axes() {
        let a = Affine3A::from_scale_rotation_translation(Vec3::splat(2.5), Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(6.0, 10.0, 50.0));
        let stage = TableStage::fitted(a, Vec3::ZERO, Vec3::new(16.0, 0.0, 0.1));
        assert!(stage.active && stage.player == Vec3::new(6.0, 50.0, -10.0));
        assert!(stage.dealer.distance(Vec3::new(6.0, 50.25, -50.0)) < 1e-4);
        assert!(stage.offset(1.0, 1.0, 0.0).distance(Vec3::new(2.5, 0.0, -2.5)) < 1e-4);
    }

    #[test]
    fn neutral_seats_frame_both_hands_and_closeups_stay_above_the_felt() {
        let stage = TableStage::fitted(Affine3A::IDENTITY, Vec3::ZERO, Vec3::X * 16.0);
        for third_person in [false, true] {
            let view = Presentation { third_person, ..default() };
            for shot in [Shot::Wide, Shot::Play, Shot::Reveal, Shot::Pay] {
                let (camera, fov) = shot.frame(&stage, &view, stage.player);
                for point in [stage.player, stage.dealer, stage.offset(5.0, 2.5, 0.0)] {
                    let local = camera.rotation.inverse() * (point - camera.translation);
                    assert!(local.y.abs() < -local.z * (fov.to_radians() * 0.5).tan(), "{shot:?} {local:?}");
                }
            }
            let (camera, _) = Shot::Inspect(Seat::Dealer).frame(&stage, &view, stage.dealer);
            assert!(camera.translation.y > 15.0 && camera.forward().y < -0.95);
        }
    }
}
