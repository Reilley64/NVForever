//! Two groups of real casino chips: the player's stake and the difference paid
//! or swept away. All amounts are read from the session, never written back.

use super::{chips, Chips, ModelCtx, RenderLayers, Session, BET_FORWARD, BET_LEFT};
use bevy::prelude::*;

pub(super) struct Wager {
    pub change: Chips,
    /// First card's scheduled deal time (round identity), and when the stake moved.
    pub placed: Option<(f32, f32)>,
}

const RAIL: f32 = -0.5;
const BET: f32 = 4.5;
const BANK: f32 = 17.0;

fn slide(from: f32, to: f32, progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    from + (to - from) * t * t * (3.0 - 2.0 * t)
}

/// (Amount, distance towards dealer) of each group. The simulation can have
/// paid a natural before a single card is visible; wait for the result cue.
fn piles(stake: u32, placed: Option<f32>, paid: Option<(f32, u32)>, now: f32) -> [(u32, f32); 2] {
    let Some((at, back)) = paid.filter(|(t, _)| now >= *t) else {
        let here = placed.map_or(RAIL, |t| slide(RAIL, BET, (now - t) / 0.38));
        return [(stake, here), (0, BANK)];
    };
    let t = now - at;
    let returned = (stake.min(back), slide(BET, RAIL, t / 0.46));
    let change = if back >= stake {
        (back - stake, slide(BANK, RAIL + 2.2, t / 0.68))
    } else {
        (if t < 0.62 { stake - back } else { 0 }, slide(BET, BANK, t / 0.62))
    };
    [returned, change]
}

impl Wager {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw(&mut self, commands: &mut Commands, stake: &mut Chips, s: &Session, now: f32, player: Vec3, dealer: Vec3, models: &mut ModelCtx, transforms: &mut Query<&mut Transform>) {
        let deal = s.shown.first().map(|c| c.since);
        if self.placed.map(|(first, _)| first) != deal {
            self.placed = deal.map(|first| (first, now));
        }
        let value = if deal.is_some() || s.paid.is_some() { s.table.staked() } else { s.bet };
        let groups = piles(value, self.placed.map(|(_, t)| t), s.paid, now);
        let forward = (dealer - player).with_z(0.0).normalize_or(Vec3::X);
        let left = Vec3::Z.cross(forward);
        // Keep a clear lane beside the first hand, away from both fans after a split.
        for (pile, (amount, along)) in [stake, &mut self.change].into_iter().zip(groups) {
            chips(commands, pile, amount, player, dealer, models, (&RenderLayers::layer(0), Mat4::IDENTITY));
            // Curve around the exposed hole card on the way to the bank.
            let across = slide(5.5, 8.0, (along - BET) / 7.0);
            let offset = forward * (along + BET_FORWARD) + left * (across + BET_LEFT) - Vec3::Z * 0.13;
            if let Ok(mut tr) = transforms.get_mut(pile.root) {
                tr.set_if_neq(Transform::from_translation(offset));
            } else {
                commands.entity(pile.root).insert(Transform::from_translation(offset));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wager_moves_even_when_deal_keeps_the_preview_amount_and_payout_waits() {
        let paid = Some((3.0, 25));
        assert_eq!(piles(10, None, None, 0.0)[0], (10, RAIL));
        assert_eq!(piles(10, Some(0.0), paid, 2.99), [(10, BET), (0, BANK)]);
        let [stake, win] = piles(10, Some(0.0), paid, 3.3);
        assert!(stake.1 < BET && win.1 > BET && win.1 < BANK);
        assert_eq!(stake.0 + win.0, 25);
    }

    #[test]
    fn sweep_only_the_loss_and_leave_the_exact_return() {
        for back in [0, 5, 10, 20] {
            let [stake, change] = piles(10, None, Some((1.0, back)), 2.0);
            assert_eq!(stake.0 + change.0, back);
            assert_eq!(stake.1, RAIL);
        }
    }
}
