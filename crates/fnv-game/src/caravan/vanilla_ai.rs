//! NPC strategy [documented: CaravanMenu_ProcessAI, blk_00740000_od.cpp:1494–2498].
//! Opening preferences depend on hand composition. In the war, building, repairs and
//! attacks compete on priority; discards compete only when there are no such plays.

use super::{Caravan, Card, ChaCha8Rng, Game, Move, Phase, Rank, Side, Suit, TRACKS};
use std::cmp::Reverse;

/// The menu takes the first sorted choice without a random draw. For equal priorities
/// assume scan order [hypothesis]: own lanes 3..5, then rival lanes 0..2, then hand
/// index and row. Lane 5 faces lane 0 (CaravanMenu::CheckCaravanResult, caravanmenu.cpp:14288).
pub fn choose(g: &Game, side: usize, difficulty: i32, _rng: &mut ChaCha8Rng) -> Option<Move> {
    let moves = g.moves_for(side);
    let fallback = *moves.first()?;
    let me = &g.sides[side];
    let rival = &g.sides[Game::other(side)];
    if g.phase == Phase::Opening {
        return opening(me, side, difficulty).filter(|&m| g.legal(side, m).is_ok()).or(Some(fallback));
    }

    let play = moves
        .iter()
        .filter_map(|&m| {
            let Move::Play { card, side: target, track, on } = m else { return None };
            let rank = me.hand[card].rank;
            let (lane, score) = if target == side {
                (TRACKS - 1 - track, build(me, rival, track, rank, on, difficulty)?)
            } else {
                (TRACKS + track, attack(&rival.caravans[track], rank, on?)?)
            };
            Some(((Reverse(score), lane, card, on), m))
        })
        .min_by_key(|&(key, _)| key);
    if let Some((_, m)) = play {
        return Some(m);
    }

    // The highest rank's *hand index*, not its rank, competes against scrapping a lane.
    let highest = me.hand.iter().enumerate().min_by_key(|(_, c)| Reverse(c.rank)).map(|(i, _)| i);
    let jacks = rival.hand.iter().filter(|c| c.rank == Rank::Jack).count() as i32;
    moves
        .iter()
        .filter_map(|&m| match m {
            Move::Discard { card } if Some(card) == highest => Some(((Reverse(card as i32), 0), m)),
            // With no draw, prefer spending an unscored card to dismantling its only target.
            Move::Play { .. } if me.deck.is_empty() => Some(((Reverse(0), 0), m)),
            Move::DiscardTrack { track } if !me.caravans[track].sold() => {
                let excess = me.caravans[track].value() as i32 - 26;
                let score = match difficulty {
                    ..=0 => excess,
                    1..=2 => 2 * excess,
                    _ => 2 * excess - 5 * jacks,
                };
                Some(((Reverse(score), TRACKS - track), m))
            }
            _ => None,
        })
        .min_by_key(|&(key, _)| key)
        .map(|(_, m)| m)
        .or(Some(fallback))
}

fn opening(me: &Side, side: usize, difficulty: i32) -> Option<Move> {
    let hand = &me.hand;
    let high = |c: &Card| matches!(c.rank, Rank::Num(6..=10));
    let low = |c: &Card| matches!(c.rank, Rank::Num(1..=3));
    let highs = hand.iter().filter(|c| high(c)).count();
    let lows = hand.iter().filter(|c| low(c)).count();
    let faces = hand.iter().filter(|c| c.rank.is_face()).count();
    // At difficulties 1–2, fours and fives count against keeping the opening hand.
    let redraw = if (1..=2).contains(&difficulty) { hand.len() - highs - lows > 5 } else { faces > 5 };
    if redraw || faces == hand.len() {
        let card = if difficulty < 1 {
            hand.iter().rposition(|c| c.rank.is_face())?
        } else {
            // First Joker, first Queen, last King, last Jack, in that order.
            hand.iter()
                .position(|c| c.rank == Rank::Joker)
                .or_else(|| hand.iter().position(|c| c.rank == Rank::Queen))
                .or_else(|| hand.iter().rposition(|c| c.rank == Rank::King))
                .or_else(|| hand.iter().rposition(|c| c.rank == Rank::Jack))
                .unwrap_or(0)
        };
        return Some(Move::Discard { card });
    }
    let card = match difficulty {
        ..=0 => hand.iter().rposition(|c| !c.rank.is_face()),
        1..=2 if highs > lows => hand.iter().position(high),
        1..=2 => hand.iter().position(low),
        _ => hand.iter().enumerate().filter_map(|(i, c)| Some((c.rank.number()?.abs_diff(6), i))).min().map(|(_, i)| i),
    }
    .or_else(|| hand.iter().position(|c| !c.rank.is_face()))?;
    // The opening scans lanes 5 down to 3 (CaravanMenu_DoIdle, caravanmenu.cpp:17671–17684).
    let track = me.caravans.iter().position(Caravan::is_empty)?;
    Some(Move::Play { card, side, track, on: None })
}

fn build(me: &Side, rival: &Side, track: usize, rank: Rank, on: Option<usize>, difficulty: i32) -> Option<i32> {
    let pile = &me.caravans[track];
    let opposite = &rival.caravans[track];
    let total = pile.value() as i32;
    let other = opposite.value() as i32;
    let losing_sale = pile.sold() && opposite.sold() && total < other;
    match rank {
        Rank::Num(n) if losing_sale => {
            let after = total + i32::from(n);
            // Assume priority zero for a legal bust queued without a priority [hypothesis].
            Some(match after {
                27.. => 0,
                _ if after > other => 100 - (after - other),
                _ if after == other => 50,
                _ => after - 1,
            })
        }
        Rank::Num(n) => {
            let after = total + i32::from(n);
            (after <= 26).then_some(after)
        }
        Rank::King if !losing_sale => {
            let row = pile.cards[on?].value() as i32;
            // Already sold: the estimate adds the doubled row, not just its increase.
            let (after, bonus) = if total >= 21 { (total + 2 * row, 0) } else { (total + row, if difficulty == 2 { -5 } else { 1 }) };
            (after <= 26).then_some(after + bonus)
        }
        Rank::Jack if total > 26 => {
            let after = total - pile.cards[on?].value() as i32;
            (after <= 26).then_some(100 - (26 - after))
        }
        Rank::Jack if losing_sale => {
            // Score the rival's row but play on our own (ProcessAI:1848–1887;
            // DoIdle:17728–17744 uses the package lane even for an attack).
            let after = other - opposite.cards.get(on?)?.value() as i32;
            let lead = total - after;
            (lead > 0).then_some(if after > 21 { 100 - lead } else { 75 + lead })
        }
        // At 1–2 the estimate subtracts both losses from an already negative lead.
        Rank::Joker if losing_sale && difficulty >= 3 => joker_score(me, rival, track, pile.cards[on?].base()),
        _ => None,
    }
}

fn attack(pile: &Caravan, rank: Rank, row: usize) -> Option<i32> {
    let total = pile.value() as i32;
    let value = pile.cards[row].value() as i32;
    match rank {
        Rank::Jack if total <= 26 => Some(26 - (total - value) + if total >= 21 { 25 } else { 0 }),
        Rank::King if total + value > 26 => Some(total + value - 1),
        // ProcessAI:2266–2270,2333–2335 requires both an occupied and empty row for a Queen.
        _ => None,
    }
}

/// Hard Joker estimates are not the actual removal rules (ProcessAI:1914–2079).
/// Count aces for an ace, otherwise use the printed rank as a suit code. Add the
/// target's value to the estimated loss, and compare lanes in storage, not paired, order.
fn joker_score(me: &Side, rival: &Side, track: usize, base: u32) -> Option<i32> {
    let loss = |pile: &Caravan| -> i32 {
        pile.cards
            .iter()
            .filter(|p| if base == 1 { p.base() == 1 } else { Some(p.card.suit) == Suit::from_code(base) })
            .map(|p| p.base() as i32)
            .sum()
    };
    let estimate = |i: usize| {
        let ours = TRACKS - 1 - i;
        let a = &me.caravans[ours];
        let b = &rival.caravans[i];
        let lost = loss(a) + if ours == track { base as i32 } else { 0 };
        let remaining = a.value() as i32 - lost;
        let theirs = b.value() as i32;
        let removed = loss(b);
        (remaining, lost, theirs - removed, remaining - theirs - removed)
    };
    let mut score = if estimate(track).3 > 0 { 75 } else { 0 };
    let mut best = 0;
    for i in 0..TRACKS {
        let (after, lost, other, lead) = estimate(i);
        let pile = &me.caravans[TRACKS - 1 - i];
        if pile.sold() {
            if after < 21 {
                score += 2 * lost - 25;
            }
            if lead < 0 && (21..=26).contains(&other) {
                score -= lead + 25;
            }
        } else if pile.over() {
            score += match after {
                ..=20 => 2 * after,
                21..=26 => 2 * after + 25,
                _ => lost,
            };
        }
        if rival.caravans[i].sold() && other < 21 {
            score += 46 - other;
        }
        // Each positive partial score is a candidate, even if a later lane hurts it.
        best = best.max(score);
    }
    (best > 0).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::super::{Placed, OPPONENT, PLAYER};
    use super::*;
    use rand_core::{RngCore, SeedableRng};

    fn cards(list: &str) -> Vec<Card> {
        list.split_whitespace().map(|s| Card::parse(s).unwrap()).collect()
    }

    fn table(hand: &str, mine: &str, theirs: &str) -> Game {
        let mut sides = [Side::default(), Side::default()];
        sides[OPPONENT].hand = cards(hand);
        sides[OPPONENT].deck = cards("2c 3c 4c");
        sides[PLAYER].hand = cards("9s");
        for (side, list) in [(OPPONENT, mine), (PLAYER, theirs)] {
            sides[side].caravans[0].cards = cards(list).into_iter().map(|card| Placed { card, faces: vec![] }).collect();
        }
        Game { sides, turn: OPPONENT, phase: Phase::War, winner: None, moves: 0 }
    }

    fn pick(g: &Game, difficulty: i32) -> Move {
        choose(g, OPPONENT, difficulty, &mut ChaCha8Rng::seed_from_u64(1)).unwrap()
    }

    fn own(card: usize, on: Option<usize>) -> Move {
        Move::Play { card, side: OPPONENT, track: 0, on }
    }

    #[test]
    fn opening_uses_last_number_majority_or_nearest_six() {
        let mut g = table("9h 7d 2s 5c 3h Jd Qs Kd", "", "");
        g.phase = Phase::Opening;
        assert_eq!(pick(&g, 0), own(4, None));
        assert_eq!(pick(&g, 1), own(2, None)); // tied counts favor low
        assert_eq!(pick(&g, 2), own(2, None));
        assert_eq!(pick(&g, 3), own(1, None)); // tied distances favor first
        g.sides[OPPONENT].hand = cards("4h 5d Js Kc Qh Jo 10d 8c");
        assert_eq!(pick(&g, 1), Move::Discard { card: 5 });
        assert_eq!(pick(&g, 3), own(1, None));
        g.sides[OPPONENT].hand = cards("Js Qs Jo Kd Jd Qd");
        assert_eq!(pick(&g, 0), Move::Discard { card: 5 });
        assert_eq!(pick(&g, 3), Move::Discard { card: 2 });
    }

    #[test]
    fn only_difficulty_two_penalizes_building_with_a_king() {
        let g = table("6h Kh", "10h 7h", "");
        assert_eq!(pick(&g, 1), own(1, Some(1)));
        assert_eq!(pick(&g, 2), own(0, None));
        assert_eq!(pick(&g, 3), own(1, Some(1)));
    }

    #[test]
    fn sold_but_behind_prefers_smallest_winning_margin() {
        let g = table("4h 2h 3h", "10h 8h 4h", "10d 9d 5d");
        assert_eq!(pick(&g, 0), own(2, None));
    }

    #[test]
    fn jack_priorities_distinguish_attack_repair_and_losing_sale() {
        let mut g = table("Jd", "", "10d 9d 5d");
        assert_eq!(pick(&g, 1), Move::Play { card: 0, side: PLAYER, track: 0, on: Some(0) });
        g = table("Jd", "10h 9h 8h 4h", "10d 9d 5d");
        assert_eq!(pick(&g, 1), own(0, Some(2)));
        g = table("Jd", "8h 10h 4h", "10d 9d 5d");
        assert_eq!(pick(&g, 1), own(0, Some(0))); // rival's ten picks our eight
    }

    #[test]
    fn hard_joker_estimates_suit_from_printed_rank() {
        let g = table("Jo", "10h 9h 3h", "10d 9s 5c");
        assert_eq!(pick(&g, 2), Move::Discard { card: 0 });
        assert_eq!(pick(&g, 3), own(0, Some(2))); // three estimates Diamonds
    }

    #[test]
    fn discards_compete_by_index_excess_and_visible_jacks() {
        let mut g = table("Qh Qd Qs Qc Jo", "10h 9h 8h 2h", "");
        assert_eq!(pick(&g, 0), Move::Discard { card: 4 });
        assert_eq!(pick(&g, 2), Move::DiscardTrack { track: 0 });
        assert_eq!(pick(&g, 3), Move::DiscardTrack { track: 0 });
        g.sides[PLAYER].hand = cards("Jd");
        assert_eq!(pick(&g, 3), Move::Discard { card: 4 });
    }

    #[test]
    fn exhausted_deck_can_still_use_an_unscored_face() {
        let mut g = table("Qh", "8d", "");
        g.sides[OPPONENT].deck.clear();
        assert_eq!(pick(&g, 3), own(0, Some(0)));
    }

    #[test]
    fn tied_choices_do_not_consume_randomness() {
        let g = table("6h 6d", "", "");
        let mut rng = ChaCha8Rng::seed_from_u64(42);
        let mut control = rng.clone();
        assert_eq!(choose(&g, OPPONENT, 1, &mut rng), Some(Move::Play { card: 0, side: OPPONENT, track: 2, on: None }));
        assert_eq!(rng.next_u32(), control.next_u32());
        assert_eq!(choose(&g, PLAYER, 1, &mut rng), None);
    }

    #[test]
    fn seeded_games_always_advance() {
        let deck = cards("Ah 2h 3h 4h 5h 6h 7h 8h 9h 10h Jh Qh Kh Jo Ad 2d 3d 4d 5d 6d 7d 8d 9d 10d Jd Qd Kd Jo 3s 7c");
        for level in 0..=3 {
            let mut rng = ChaCha8Rng::seed_from_u64(level as u64);
            let mut g = Game::new(deck.clone(), deck.clone(), &mut rng);
            while g.phase != Phase::Over {
                assert!(g.moves < 120, "stalled at difficulty {level}");
                let side = g.turn;
                let m = choose(&g, side, level, &mut rng).expect("active side needs a legal move");
                g.apply(side, m).unwrap();
            }
        }
    }
}
