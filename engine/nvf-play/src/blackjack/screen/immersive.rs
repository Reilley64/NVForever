//! Keep the middle of the felt clear. These are also the redraw key: changing the
//! camera angle doesn't rebuild the UI, but a landing or a flip does.

use super::{amber, at, u, BlackjackButton, BlackjackInput, Button, Ctx, FontKind, Session, EDGE};
use crate::blackjack::{outcome_word, CARD_SECONDS, REVEAL_SECONDS};
use crate::pad::{at_menu, hint};
use bevy::prelude::*;
use fnv_game::blackjack::{total, Card, Seat};
use fnv_util::words::{tr, trf};

#[derive(Debug)]
pub(super) struct Hud {
    pub(super) camera: String,
    bank: String,
    standing: String,
    hands: Vec<(String, bool)>,
    dealer: Option<String>,
    result: Option<String>,
    actions: Vec<(&'static str, String, BlackjackInput)>,
}

fn names(cards: &[Card]) -> String {
    cards.iter().map(|c| c.short()).collect::<Vec<_>>().join("  ")
}

impl Hud {
    pub(super) fn read(s: &Session, now: f32, show_total: bool) -> Self {
        // The table already knows the whole deal, including the hole card and any
        // dealer draws. Count only cards that have actually come to rest face up.
        let flipped = s.reveal.is_some_and(|t| now >= t + REVEAL_SECONDS);
        let cards = |seat| s.shown.iter()
            .filter(|c| c.seat == seat && now >= c.since + CARD_SECONDS && (seat != Seat::Dealer || c.index != 1 || flipped))
            .map(|c| c.card).collect::<Vec<_>>();
        let up = cards(Seat::Dealer);
        let dealer = (!up.is_empty()).then(|| format!("{}   {}", trf("Dealer: {cards}", &[("cards", &names(&up))]), hint(&[KeyCode::ArrowUp], at_menu(fnv_game::blackjack::MENU_CODE))));
        let busy = s.busy(now);
        let split = s.table.hands.len() > 1;
        let mut hands = Vec::new();
        for i in 0..s.table.hands.len() {
            let hand = cards(Seat::Hand(i));
            if hand.is_empty() {
                continue;
            }
            // A split bust can advance `active` before the hit even leaves the shoe.
            let active = !busy && !s.betting() && i == s.table.active;
            let mut label = if show_total { super::hand_total(total(&hand)) } else { format!("{}:", tr("You")) };
            if split {
                label = format!("{}{}   {label}", if active { "> " } else { "  " }, i + 1);
            }
            let mut line = format!("{label}   {}", names(&hand));
            if !split || active {
                line.push_str(&format!("   {}", hint(&[KeyCode::ArrowDown], at_menu(fnv_game::blackjack::MENU_CODE))));
            }
            hands.push((line, !split || active));
        }

        // Settlement credits both balances immediately. Hide that credit until the
        // result is due AND the final card has landed (DEAL_GAP < CARD_SECONDS).
        let mut chips = s.chips;
        let mut earnings = s.earnings;
        let mut bet = super::shown_bet(s);
        let mut result = None;
        if let Some((at, paid)) = s.paid {
            let stake = s.table.staked();
            let net = i64::from(paid) - i64::from(stake);
            if now < at {
                chips = chips.saturating_sub(paid);
                earnings = earnings.saturating_sub(net);
                bet = stake;
            } else if now < at + 2.8 {
                // A split natural may settle without a reveal. Don't repeat the
                // dealer total from the stock result line in a face-down round.
                let words: Vec<_> = s.table.hands.iter().filter_map(|h| h.outcome.map(outcome_word)).collect();
                result = Some(format!("{}   {net:+}", words.join(" / ")));
            }
        } else if s.status.as_ref().is_some_and(|line| *line == s.short_chips()) {
            // A new bet clears `paid` but not the stock menu's last result.
            result = s.status.clone();
        }
        let bank = format!("{} {chips}    {}", tr("Your chips:"), trf("Bet: {bet}", &[("bet", &bet)]));
        let standing = format!("{} {earnings}", s.earnings_title());
        let actions = if busy { Vec::new() } else { s.buttons().into_iter().flatten().collect() };
        Self { bank, standing, hands, dealer, result, actions, camera: String::new() }
    }

    pub(super) fn spawn(&self, root: &mut ChildSpawnerCommands, c: &mut Ctx, view_w: f32) {
        const ROW: f32 = 38.0;
        let camera = self.camera.as_str();
        let width = |text: &str| c.text_width(FontKind::Menu, text);
        let hint_w = self.actions.iter().map(|(_, h, _)| width(h)).fold(width(camera), f32::max);
        let right = self.actions.iter().map(|(l, _, _)| width(l)).fold(width(tr("Camera")), f32::max) + 14.0 + hint_w;
        let bank = width(&self.bank).max(width(&self.standing));
        let left = self.hands.iter().map(|(h, _)| width(h)).fold(bank, f32::max);
        let center = self.result.as_deref().map_or(0.0, width);
        let needed = if center > 0.0 { (left + right).max(2.0 * bank.max(right) + center) } else { left + right };
        let _units = crate::interface::units_at((crate::interface::menu_scale() * 0.86).min(view_w / (needed + EDGE * 4.0)));
        let bright = amber(255.0);
        let dim = amber(198.0);
        let mut text = |p: &mut ChildSpawnerCommands, words: &str, x: f32, y: f32, align_right: bool, color: Color| {
            // Sharp already puts a dark halo under every line.
            if !crate::vector_menu::on() {
                c.text_in(p, FontKind::Menu, words, x + 1.5, y + 2.0, align_right, Color::BLACK.with_alpha(0.88));
            }
            c.text_in(p, FontKind::Menu, words, x, y, align_right, color)
        };
        let bottom = Node { position_type: PositionType::Absolute, bottom: u(EDGE), width: u(0.0), height: u(0.0), ..default() };
        root.spawn(Node { left: u(EDGE), ..bottom.clone() }).with_children(|p| {
            text(p, &self.standing, 0.0, -ROW, false, dim);
            text(p, &self.bank, 0.0, -2.0 * ROW, false, bright);
            for (i, (line, current)) in self.hands.iter().rev().enumerate() {
                text(p, line, 0.0, -(3.25 + i as f32) * ROW, false, if *current { bright } else { dim });
            }
        });
        if let Some(line) = &self.dealer {
            root.spawn(Node { right: u(EDGE), top: u(EDGE), bottom: Val::Auto, ..bottom.clone() }).with_children(|p| {
                text(p, line, 0.0, 0.0, true, bright);
            });
        }
        if let Some(line) = &self.result {
            root.spawn(Node { left: Val::Percent(50.0), ..bottom.clone() }).with_children(|p| {
                text(p, line, -center * 0.5, -2.0 * ROW, false, bright);
            });
        }
        root.spawn(Node { right: u(EDGE), ..bottom }).with_children(|p| {
            let mut prompt = |p: &mut ChildSpawnerCommands, label: &str, key: &str, y: f32, color: Color| {
                let w = text(p, label, -hint_w - 14.0, y, true, color);
                text(p, key, -hint_w, y, false, color);
                w + 14.0 + hint_w
            };
            prompt(p, tr("Camera"), camera, -ROW, dim);
            for (i, (label, key, cmd)) in self.actions.iter().rev().enumerate() {
                let y = -(2.25 + i as f32) * ROW;
                let w = prompt(p, label, key, y, bright);
                p.spawn((Button, BlackjackButton(*cmd), at(-w - 6.0, y - 6.0, w + 12.0, ROW)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blackjack::{tests::session, Shown};
    use fnv_game::blackjack::Action;

    fn deal(stack: &str) -> Session {
        let mut s = session();
        s.table.stack(&stack.split_whitespace().map(|c| Card::parse(c).unwrap()).collect::<Vec<_>>());
        s.table.deal(s.bet, s.chips).unwrap();
        s
    }

    #[test]
    fn a_dealer_draw_and_the_money_it_pays_wait_for_the_landing() {
        let mut s = deal("9h 5c 10d 8s Qh");
        s.table.act(Action::Stay, 475).unwrap();
        for (seat, index, since) in [(Seat::Hand(0), 0, 0.0), (Seat::Dealer, 0, 0.45), (Seat::Hand(0), 1, 0.9), (Seat::Dealer, 1, 1.35), (Seat::Dealer, 2, 4.0)] {
            let card = if seat == Seat::Dealer { s.table.dealer[index] } else { s.table.hands[0].cards[index] };
            s.shown.push(Shown { seat, index, since, card });
        }
        s.reveal = Some(3.0);
        s.busy_until = 5.8;
        s.paid = Some((4.45, 50));
        s.align_payment();
        assert_eq!(s.paid, Some((4.0 + CARD_SECONDS, 50)));
        s.chips = 525;
        s.earnings = 25;
        let first = Hud::read(&s, 0.7, true);
        assert!(first.dealer.is_none() && first.hands[0].0.starts_with("Your hand: 9 "));
        assert!(!first.hands[0].0.contains("10d"));
        assert!(!Hud::read(&s, 3.1, false).dealer.unwrap().contains("8s"));
        let in_flight = Hud::read(&s, 4.5, false);
        let up = in_flight.dealer.unwrap();
        assert!(up.contains("8s") && !up.contains("Qh"));
        assert!(!in_flight.hands[0].0.contains("19"), "total disabled");
        assert!(in_flight.bank.contains("475") && in_flight.standing.ends_with(" 0"));
        assert!(in_flight.actions.is_empty() && in_flight.result.is_none());
        let landed = Hud::read(&s, 4.7, true);
        assert!(landed.dealer.unwrap().contains("Qh") && landed.hands[0].0.contains("19"));
        assert!(landed.bank.contains("525") && landed.standing.ends_with(" 25"));
        assert_eq!(landed.result.as_deref(), Some("You win   +25"));
        assert!(Hud::read(&s, 8.0, true).result.is_none());
    }

    #[test]
    fn a_switch_moves_the_marker_and_a_split_natural_keeps_the_hole_card_hidden() {
        for stack in ["8h 9c 8d 7s 2d 3h", "Ah 9h As 9c Kh 2c"] {
            let mut s = deal(stack);
            s.table.act(Action::Split, 475).unwrap();
            for (i, h) in s.table.hands.iter().enumerate() {
                for (index, &card) in h.cards.iter().enumerate() {
                    s.shown.push(Shown { seat: Seat::Hand(i), index, card, since: 0.0 });
                }
            }
            for (index, &card) in s.table.dealer.iter().enumerate() {
                s.shown.push(Shown { seat: Seat::Dealer, index, card, since: 0.0 });
            }
            if stack.starts_with('8') {
                assert!(Hud::read(&s, 1.0, false).hands[0].0.starts_with("> 1"));
                s.table.act(Action::Switch, 450).unwrap();
                let switched = Hud::read(&s, 1.0, false);
                assert!(!switched.hands[0].1 && switched.hands[1].0.starts_with("> 2"));
            } else {
                s.paid = Some((1.0, s.table.hands.iter().map(|h| h.paid).sum()));
                s.status = Some("Blackjack / Blackjack. Dealer has 18.".into());
                let settled = Hud::read(&s, 1.1, true);
                assert!(!settled.dealer.unwrap().contains("9c"));
                let result = settled.result.unwrap();
                assert!(result.contains("Blackjack") && !result.contains("18"));
            }
        }
    }
}
