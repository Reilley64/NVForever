//! Slot machines at the casinos (docs/spec-notes/slots.md): the reels laid out from the
//! casino record's reel stops, a spin, the payline's net payout, and the bet's limits.
//! The casino record, the player's earnings and the winnings levels are `crate::casino`'s; the engine draws the menu (nvf-play `slots`).

use crate::game::Game;
use fnv_sim::FormId;
use rand_chacha::ChaCha8Rng;
use rand_core::RngCore;

/// The help message shown the first time the menu opens (slots.md §5) [observed:
/// FalloutNV.esm MESG `HelpSlots`, flags Message Box and Auto Display].
pub const HELP_MESSAGE: FormId = FormId(0x0017_2096);
/// The menu's code to scripts (slots.md §1) [documented: GECK wiki MenuMode /
/// `fnv_ui::value::MENU_CLASSES`, `SlotMachineMenu = 1080`].
pub const MENU_CODE: u16 = 1080;
/// Symbols on a reel: 1 to 6 and W [documented: GECK wiki GetCasinoReelStops].
pub const SYMBOLS: usize = 7;
/// The winning symbol W, the seventh (index 6) [documented: same page].
pub const W: u8 = 6;
/// Stops on a reel [documented: "must equal 14", same page].
pub const STOPS: usize = 14;
/// Positions on the physical drum, including the blank after each picture.
pub const FACES: usize = STOPS * 2;
/// Reels.
pub const REELS: usize = 3;
/// Net payouts, not returns including the stake (SlotMachineMenu::Update, slots.md §3).
pub const THREE_PAY: [u32; 6] = [10, 20, 30, 40, 60, 100];
/// One, two and three W (cherries) anywhere on the line.
pub const W_PAY: [u32; 3] = [2, 5, 10];
/// The symbols' names, by what their pictures show (slots.md §2) [observed: the CSNO ICON
/// order and the textures].
pub const NAMES: [&str; SYMBOLS] = ["Bell", "BAR", "Seven", "Lemon", "Grapes", "Orange", "Cherry"];
const PLURALS: [&str; SYMBOLS] = ["bells", "BARs", "sevens", "lemons", "grapes", "oranges", "cherries"];

/// A symbol's name in the plural ("oranges").
pub fn plural(symbol: u8) -> &'static str {
    PLURALS.get(symbol as usize).copied().unwrap_or("?")
}

/// The draw table is not the visible drum. It holds face codes: 2 * ICON index for
/// a picture, the following odd code for the spacer after it (slots.md §3).
pub struct Reel {
    codes: [u8; FACES],
    draw_count: usize,
}

/// Deal in passes, consuming one of each remaining kind. SetupActiveReels advances
/// the code once even for a skipped kind, twice for a symbol/spacer pair.
pub fn reel(stops: &[u32; SYMBOLS]) -> Option<Reel> {
    if stops.iter().map(|&n| u64::from(n)).sum::<u64>() != STOPS as u64 {
        return None;
    }
    let active = stops.iter().filter(|&&n| n != 0).count();
    let mut codes = [0; FACES];
    let mut pairs = codes.chunks_exact_mut(2);
    for pass in 0..*stops.iter().max().unwrap() {
        let mut code = 0;
        for &count in stops {
            if pass < count {
                pairs.next().unwrap().copy_from_slice(&[code, code + 1]);
                code += 1;
            }
            code += 1;
        }
    }
    Some(Reel { codes, draw_count: 2 * active - 1 })
}

/// The physical drum repeats the seven pictures and their spacers twice.
pub fn line_at(stops: [usize; REELS]) -> [u8; REELS] {
    stops.map(|s| (s % (2 * SYMBOLS)) as u8)
}

pub fn name(code: u8) -> &'static str {
    if code % 2 == 0 { NAMES[code as usize / 2] } else { "Blank" }
}

const CHERRY: u8 = W * 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Miss,
    Pair,
    OneCherry,
    TwoCherries,
    Triple(usize),
}

/// InterpretSpin: cherries pay anywhere; an ordinary pair only matters to Luck.
fn hit(line: [u8; REELS]) -> Hit {
    let [a, b, c] = line;
    if a == b && b == c && a % 2 == 0 {
        return Hit::Triple(a as usize / 2);
    }
    match line.iter().filter(|&&x| x == CHERRY).count() {
        1 => Hit::OneCherry,
        2 => Hit::TwoCherries,
        _ if (a % 2 == 0 && (a == b || a == c)) || (b % 2 == 0 && b == c) => Hit::Pair,
        _ => Hit::Miss,
    }
}

/// AdjustReels. None requests another full spin, including a fresh Luck roll.
fn adjust(mut line: [u8; REELS], luck: i32, roll: i32) -> Option<[u8; REELS]> {
    // Even at high Luck a miss must have a way out of the retry loop.
    // Keep roll zero unadjusted, as at Luck 15.
    if roll + 10 * (luck - 5).abs().min(10) <= 100 {
        return Some(line);
    }
    match hit(line) {
        Hit::Miss if luck > 5 => return None,
        Hit::Pair | Hit::TwoCherries if luck > 5 => {
            let [a, b, c] = line;
            let (pair, other) = if a == b { (a, c) } else if a == c { (a, b) } else { (b, a) };
            if i32::from(pair.abs_diff(other)).pow(2) <= luck {
                line = [pair; REELS];
            }
        }
        Hit::OneCherry if luck > 5 => {
            // Vanilla's next-index check wraps at 2, not 3. A middle cherry
            // therefore compares the left reel with itself. The last blank wins ties.
            let cherry = line.iter().position(|&x| x == CHERRY).unwrap();
            let prev = (cherry + 2) % REELS;
            let next = if cherry == 0 { 1 } else { 0 };
            if i32::from(line[prev].abs_diff(line[next])) <= luck {
                let blank = line.iter().rposition(|&x| x % 2 != 0);
                if blank.is_none() || blank == Some(prev) {
                    line[prev] = line[next];
                } else {
                    line[next] = line[prev];
                }
            }
        }
        Hit::Triple(_) if luck < 5 => {
            // High triples wrap to three bells, still a win.
            line = [if line[0] < 6 { line[0] + 1 } else { 0 }; REELS];
        }
        Hit::OneCherry | Hit::TwoCherries if luck < 5 => {
            line = line.map(|x| if x == CHERRY { CHERRY + 1 } else { x });
        }
        _ => {}
    }
    Some(line)
}

impl Reel {
    fn spin_by(&self, luck: i32, mut draw: impl FnMut() -> u32) -> [u8; REELS] {
        loop {
            let line = std::array::from_fn(|_| self.codes[draw() as usize % self.draw_count]);
            if let Some(result) = adjust(line, luck, (draw() % 100) as i32) {
                return result;
            }
        }
    }

    pub fn spin(&self, rng: &mut ChaCha8Rng, luck: i32) -> [u8; REELS] {
        self.spin_by(luck, || rng.next_u32())
    }
}

/// Net winnings in stakes; zero means the stake is lost.
pub fn multiple(line: [u8; REELS]) -> u32 {
    match hit(line) {
        Hit::Triple(i) if i == W as usize => W_PAY[2],
        Hit::Triple(i) => THREE_PAY[i],
        Hit::OneCherry => W_PAY[0],
        Hit::TwoCherries => W_PAY[1],
        Hit::Pair | Hit::Miss => 0,
    }
}

/// The line's win in words ("Three oranges", "One cherry"), none for a loss.
pub fn win_name(line: [u8; REELS]) -> Option<String> {
    win_words(line).map(str::to_string)
}

/// Three of a kind, each as one whole text, so a language file can have a line for it
/// (#3146: a text put together from "Three" and a plural cannot be translated).
const THREES: [&str; SYMBOLS] = ["Three bells", "Three BARs", "Three sevens", "Three lemons", "Three grapes", "Three oranges", "Three cherries"];

/// [`win_name`] as one of a fixed set of texts, each a key of the language files.
pub fn win_words(line: [u8; REELS]) -> Option<&'static str> {
    match hit(line) {
        Hit::Triple(i) => Some(THREES[i]),
        Hit::OneCherry => Some("One cherry"),
        Hit::TwoCherries => Some("Two cherries"),
        Hit::Pair | Hit::Miss => None,
    }
}

/// The payout list's rows: the symbols each row shows and its multiple (slots.md §3).
pub fn payout_rows() -> Vec<(Vec<u8>, u32)> {
    let mut rows: Vec<(Vec<u8>, u32)> = (0..6u8).map(|s| (vec![s; 3], THREE_PAY[s as usize])).collect();
    for (n, pay) in W_PAY.iter().enumerate() {
        rows.push((vec![W; n + 1], *pay));
    }
    rows
}

/// The machine's limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub min_bet: u32,
    pub max_bet: u32,
}

impl Limits {
    pub fn new(min_bet: u32, max_bet: u32) -> Limits {
        let min_bet = min_bet.max(1);
        Limits { min_bet, max_bet: max_bet.max(min_bet) }
    }

    /// The largest bet with `chips` carried (the minimum when fewer).
    pub fn top(&self, chips: u32) -> u32 {
        self.max_bet.min(chips).max(self.min_bet)
    }

    pub fn clamp(&self, bet: u32, chips: u32) -> u32 {
        bet.clamp(self.min_bet, self.top(chips))
    }

    /// One vanilla step, bounded by the machine and the chips carried.
    pub fn step(&self, bet: u32, up: bool, chips: u32) -> u32 {
        self.clamp(crate::casino::step_bet(bet, up, false), chips)
    }
}

/// The help message to show as the menu opens, the first time only (as roulette's).
pub fn first_help(g: &mut Game) -> Option<(String, String)> {
    // The player's tweak: no first-time help [design: docs/design/tweaks.md].
    if g.player.slots_help_shown || g.tweaks.no_tutorials {
        return None;
    }
    let m = g.data.messages.get(&HELP_MESSAGE)?;
    let text = m.text.clone()?;
    g.player.slots_help_shown = true;
    Some((m.title.clone().unwrap_or_default(), text))
}

/// A win's celebration in seconds for a line paying `multiple` times the bet: 0 on a
/// loss, 0.8 s at 2 x growing with the prize to 3 s from about 90 x [design: length scales with the prize, up to 3 seconds, small wins get a short one;
/// the curve].
pub fn celebration(multiple: u32) -> f32 {
    if multiple == 0 {
        return 0.0;
    }
    (0.4 + 0.4 * (multiple as f32).log2()).clamp(0.8, 3.0)
}

/// A request from ShowSlotMachineMenuParams (slots.md §1); the engine opens the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotsRequest {
    pub casino: FormId,
    pub min_bet: u32,
    pub max_bet: u32,
    /// 0: the casino's own.
    pub max_winnings: u32,
    /// The reference whose script asked (the slot machine activated), if any: the engine
    /// seats the player at it.
    pub machine: Option<FormId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celebrations_grow_with_the_prize_to_three_seconds() {
        assert_eq!(celebration(0), 0.0);
        assert!((celebration(2) - 0.8).abs() < 1e-5);
        assert_eq!(celebration(100), 3.0);
        let mut last = 0.0;
        for m in [2, 5, 10, 20, 40, 60] {
            let s = celebration(m);
            assert!(s > last && s <= 3.0, "{m}: {s}");
            last = s;
        }
    }

    #[test]
    fn the_record_deals_pairs_but_only_active_kinds_set_the_draw_bound() {
        let r = reel(&[2; 7]).unwrap();
        assert_eq!(r.codes, std::array::from_fn(|i| (i % 14) as u8));
        assert_eq!(r.draw_count, 13);
        // A skipped kind still advances the code, including on later passes.
        let skew = reel(&[7, 0, 7, 0, 0, 0, 0]).unwrap();
        assert_eq!(&skew.codes[..8], &[0, 1, 3, 4, 0, 1, 3, 4]);
        assert_eq!(skew.draw_count, 3);
        assert!(reel(&[0; 7]).is_none());
        assert!(reel(&[u32::MAX; 7]).is_none());
    }

    #[test]
    fn the_payout_list_and_words_match_the_reels() {
        let rows = payout_rows();
        assert_eq!(rows.len(), 9);
        for (i, pay) in [10, 20, 30, 40, 60, 100, 10].into_iter().enumerate() {
            let line = [2 * i as u8; REELS];
            assert_eq!(multiple(line), pay);
            assert_eq!(rows[if i == 6 { 8 } else { i }].1, pay);
            assert_eq!(win_words(line).map(str::to_string), Some(format!("Three {}", plural(i as u8))));
            assert_eq!(multiple([line[0] + 1; REELS]), 0);
        }
        for line in [[12, 0, 3], [0, 12, 0], [1, 3, 12]] {
            assert_eq!(multiple(line), 2);
            assert_eq!(win_words(line), Some("One cherry"));
        }
        for line in [[12, 12, 0], [12, 1, 12], [0, 12, 12]] {
            assert_eq!(multiple(line), 5);
            assert_eq!(win_words(line), Some("Two cherries"));
        }
        assert_eq!(win_words([1, 1, 1]), None);
        assert_eq!(win_words([0, 2, 0]), None);
    }

    #[test]
    fn strict_gate_and_repeated_retries_take_four_draws_each() {
        let r = reel(&[2; 7]).unwrap();
        let mut draws = [0, 1, 2, 51, 3, 3, 3, 99, 12, 13, 14, 50].into_iter();
        assert_eq!(r.spin_by(10, || draws.next().unwrap()), [12, 0, 1]);
        assert_eq!(draws.next(), None);
        assert_eq!(adjust([0, 1, 2], 10, 50), Some([0, 1, 2]));
        assert_eq!(adjust([0, 1, 2], 11, 50), None);
        assert_eq!(adjust([0, 1, 2], 20, 0), Some([0, 1, 2]));
        assert_eq!(adjust([0, 1, 2], 5, 99), Some([0, 1, 2]));
        assert_eq!(adjust([0, 12, 0], 1, 60), Some([0, 12, 0]));
        assert_eq!(adjust([0, 12, 0], 1, 61), Some([0, 13, 0]));
    }

    #[test]
    fn adjustments_use_face_distances_and_reclassify_the_final_line() {
        assert_eq!(adjust([2, 5, 2], 8, 99), Some([2, 5, 2]));
        assert_eq!(adjust([2, 5, 2], 9, 99), Some([2; 3]));
        assert_eq!(adjust([12, 12, 10], 6, 99), Some([12; 3]));
        assert_eq!(adjust([12, 2, 3], 7, 99), Some([12, 2, 2]));
        assert_eq!(adjust([2, 12, 3], 7, 99), Some([2, 12, 3]));
        assert_eq!(adjust([3, 2, 12], 7, 99), Some([2, 2, 12]));
        assert_eq!(adjust([12, 12, 10], 4, 99), Some([13, 13, 10]));
        assert_eq!(adjust([4; 3], 4, 99), Some([5; 3]));
        assert_eq!(adjust([12; 3], 4, 99), Some([0; 3]));
    }

    #[test]
    fn all_base_game_draws_match_the_adjustment_counts() {
        let (mut wins, mut pairs, mut spoiled, mut completed, mut retries) = (0, 0, 0, 0, 0);
        for n in 0..13u32.pow(3) {
            let line = [(n / 169) as u8, (n / 13 % 13) as u8, (n % 13) as u8];
            let pays = multiple(line) > 0;
            wins += i32::from(pays);
            pairs += i32::from(hit(line) == Hit::Pair);
            spoiled += i32::from(pays && multiple(adjust(line, 1, 99).unwrap()) == 0);
            match adjust(line, 10, 99) {
                None => retries += 1,
                Some(after) => completed += i32::from(!pays && multiple(after) > 0),
            }
        }
        assert_eq!((wins, pairs, spoiled, completed, retries), (475, 198, 471, 90, 1524));
    }

    #[test]
    fn bets_step_within_the_limits_and_the_chips() {
        let l = Limits::new(1, 75);
        assert_eq!(l.step(1, true, 500), 2);
        assert_eq!(l.step(40, true, 500), 50);
        assert_eq!(l.step(50, true, 500), 60);
        assert_eq!(l.step(75, false, 500), 70);
        assert_eq!(l.step(75, true, 500), 75);
        assert_eq!(l.step(10, false, 500), 9);
        assert_eq!(l.step(45, true, 30), 30);
        assert_eq!(l.top(500), 75);
        assert_eq!(l.top(20), 20);
        assert_eq!(l.top(0), 1);
        assert_eq!(Limits::new(0, 0), Limits { min_bet: 1, max_bet: 1 });
    }
}
