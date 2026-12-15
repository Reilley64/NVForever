# Luck at the casino games (blackjack, roulette, slots)

This fork uses separate rules for [blackjack](blackjack.md),
[roulette](roulette.md) and [slots](slots.md). The original data below explains
why the previous implementation could not determine the odds. Sections 3–6
describe the fork's comparison with the PC decompilation (revision 2b07cb3e),
not upstream clean-room findings.

## 1. What the data says

- **Luck influences the games, slightly.** The Luck loading screen (LSCR
  `LuckLoadScreen09` 0x0002B39D) says that Luck raises the skills and the critical chance,
  and that it also has a small effect on how gambling games turn out [observed:
  `fnvtool esm decode --edid LuckLoadScreen09`, FalloutNV.esm LSCR 0x0002B39D, its DESC].
  It is the only text in the ten base masters that ties Luck to gambling [observed: a
  search of their strings for Luck beside gambl/casino/blackjack/roulette/slot/odds]. A
  second loading screen, `CasinoLoadScreen01` (LSCR 0x00166D7B), says the casinos turn
  away players who win too much at the tables [observed: `fnvtool esm decode --edid
  CasinoLoadScreen01`, FalloutNV.esm LSCR 0x00166D7B, its DESC], which is the ban at the
  max winnings (blackjack.md §4), not a rule of play.
- **The Luck description does not mention it.** AVIF `AVLuck` (0x000003EE) describes
  Luck as raising the skills and the critical chance, and nothing more [observed:
  `fnvtool esm decode --edid AVLuck`, FalloutNV.esm AVIF 0x000003EE, its DESC].
- **No game setting.** No GMST of FalloutNV.esm names Luck with the casino games, and none
  names casino, gambling, blackjack, roulette, slots, chips, decks, bets or payouts; the
  only Luck GMSTs are the skill and critical ones (`fAVDCritLuckBase`, …) [observed:
  `fnvtool esm inventory`, the GMST Editor IDs].
- **No field of the casino record.** CSNO DATA holds the shuffle share, the blackjack
  payout, the reel stops, the decks, the max winnings, the chip, the winnings quest and the
  soft-17 flag (blackjack.md §2) [documented: schemas/fnv/objects.json, from xEdit;
  observed: all five casinos decoded]; nothing about Luck. The CHIP records are items; CDCK
  and CCRD are Caravan's decks and cards.
- **No script.** The four scripts of FalloutNV.esm that read or set Luck are not the
  casinos' (`GetActorValue Luck` once, `GetPermanentActorValue Luck` and `ModActorValue
  Luck` once, `SetActorValue Luck` three times) [observed: `fnvtool script decompile`]; the tables' and machines'
  scripts only open the menus (blackjack.md §1, roulette.md §1, slots.md §1).
- **The help messages say nothing of Luck.** `HelpBlackjack`, `HelpRoulette` and
  `HelpSlots` explain the rules; blackjack's says the dealer makes no choices of its own
  and always plays by the rule shown on the table, slots' that each reel stops at random
  [observed: `fnvtool esm decode --formid`, FalloutNV.esm MESG 0x00172094-0x00172096, their
  DESC].
- **The GECK wiki** export has no page on Luck and no casino page mentions it
  [observed: a search of the owner's export, 2026-12-09].

The records do not specify the probability or the rules for selecting an outcome.

## 2. Previous implementation

The upstream experiment shared a probability of redrawing an unfavourable
outcome across the three games. Its production coefficient was zero. Simply
increasing that number would not reproduce any of the three paths below.

## 3. Current Luck

[observed] The menus sample integer Luck (actor value 11) on opening.
The fork uses the current value with modifiers, bounded to 1–10. An unavailable
value defaults to 5. Deterministic test aids can still force outcomes.

## 4. Roulette

[observed: RouletteMenu::SpinWheel and DoIdle] Luck affects neither the random
pocket nor normal settlement. The original records flags relative to Luck 5
after drawing a pocket. They are not instructions to reroll a losing spin.

## 5. Slots

[observed: SlotMachineMenu::AdjustReels and InterpretSpin] The gate compares
a draw from 0 through 99 plus ten times the distance from Luck 5 with 100.
Only a value strictly above 100 triggers adjustment. An adjustment may improve
or spoil the result. It is not a guaranteed win. Reclassify the final reels
before paying the player.

## 6. Blackjack

[observed: BlackJackMenu::DealHand, DealCard and DoClick] For eligible draws,
Luck above 5 favours the player and Luck below 5 favours the dealer. The number
of candidates is the distance from 5, so Luck 6 has only one candidate while
Luck 10 has five. Samples can repeat. The choice depends on the hand total.
The first card on each side and replacement cards immediately after splitting
do not use that selection. Shared multiplayer tables keep a neutral dealer.
