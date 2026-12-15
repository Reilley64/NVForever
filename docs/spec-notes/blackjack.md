# Blackjack (the casino tables)

The original's blackjack minigame: a table of the Strip's casinos opens a menu where the
player bets the casino's chips against a dealer. Rules: `fnv_game::blackjack`; the menu:
nvf-play `blackjack.rs`; the table, the cards and the chips: nvforever `blackjack_view.rs`.

Sources: FalloutNV.esm (the CSNO records, the tables' scripts, SOUN and MESG records),
`menus\black_jack_menu.xml`, the models in `meshes\terminals\nv_blackjack\`, the GECK wiki
(owner's export) and the owner's screenshot of a Gomorrah table (2026-10-16, kept
privately). Rules below also use the static behavior comparison against fnv_decomp
2b07cb3e. B = `src/fallout/interface/menus/blackjackmenu.cpp`; U =
`blackjackmenu_ctx_variant.cpp` in that directory. These are source traces, not live tests.

## 1. Opening it

- Each casino's blackjack table is an activator whose script runs, on activation by the
  player, `ShowBlackJackMenuParams <casino> 1 200 0`, or a message instead while the
  casino's winnings quest has `bFloorManagerIncoming` set [observed: decompiled scripts
  `BlackjackTableTheTopsScript` 0x00145C85, `vGomorrahBlackjackSCRIPT` 0x00161E41, and
  0x001614D1 (Ultra-Luxe), 0x0016150F (Atomic Wrangler), 0x0016206D (Vikki & Vance)].
- `ShowBlackJackMenuParams casino [minBet] [maxBet] [maxWinnings]` (sbjmp, 0x1254) opens
  the blackjack menu for a casino form [documented: GECK wiki ShowBlackJackMenuParams;
  opcode: script-functions-catalogue.md]. Every table in the game passes min 1, max 200
  and max winnings 0 [observed: the five scripts].
- "Player must meet Casino requirements for the menu to display, such as having Casino
  Chips in the inventory and not being banned from the casino" [documented: same page].
  Otherwise a line says why [hypothesis: the words are NVForever's; the original's are
  not in the plugins].
- A `maxWinnings` of 0 means the casino's own (§2) [hypothesis: every script passes 0,
  and the casinos' records hold the caps the bans are known for].
- It is a menu: the world and the game clock stand still (`PlayState::Menu`), menu code
  1081 to scripts (`BlackJackMenu` in `fnv_ui::value::MENU_CLASSES`) [documented: GECK wiki
  MenuMode].

## 2. The casino record (CSNO)

Laid out in `schemas/fnv/objects.json` [documented: xEdit wbDefinitionsFNV.pas]:

| Field | Meaning | Gomorrah / The Tops / Ultra-Luxe [observed] |
|---|---|---|
| FULL | the casino's name | "Gommorah" (sic) / "The Tops" / "Ultra-Luxe" |
| DATA 0, f32 | reshuffle below this share remaining | 0.20 / 0.35 / 0.40 |
| DATA 4, f32 | blackjack's payout ratio | 1.5 / 1.5 / 1.5 |
| DATA 8, 7 × u32 | slot machine reel stops (not used here) | |
| DATA 36, u32 | decks in the shoe | 3 / 4 / 3 |
| DATA 40, u32 | max winnings | 9000 / 10000 / 15000 |
| DATA 44, FormID | the casino's chip (CHIP) | GomorrahChip / TheTopsChip / UltraLuxeChip |
| DATA 48, FormID | the casino's winnings quest | |
| DATA 52, u32 flags | bit 0: the dealer stays on soft 17 | unset / set / set |
| MOD3 | the blackjack table's model | `NV_Blackjack-TableG.NIF` / `…-Table.NIF` / `…-TableU.NIF` |
| ICO2 | the deck's back | `terminals\NV_PlayingCards\DeckG\cardG_Back.dds` (Gomorrah) |

- Despite the GECK wiki's description of GetCasinoShufflePercent as a percentage
  exhausted, the game compares the number remaining with the fraction of all decks
  (B:1219–1222 InitCasinoData, U:2551–2552 DoIdle).
- The felt of the Gomorrah table reads "Dealer must hit soft 17" [observed: the owner's
  screenshot], the flag being unset there: the flag set means the dealer stands on a soft
  17, unset that the dealer hits it [observed].
- The faces are the back's folder with `card<deck>_<suit><rank>.dds`, suits `c d h s`,
  ranks `01` (ace) to `13` [observed: `fnvtool bsa list` of `Fallout - Textures.bsa`].

## 3. The rules

- **Cards**: 2 to 10 count their number, jacks, queens and kings 10, an ace 1 or 11,
  whichever is better; over 21 is a bust and loses at once [documented: the help message
  `HelpBlackjack` 0x00172094].
- **The shoe**: shuffle restores the count without reordering the cards. Reset below
  the casino's fraction between rounds, or below five before drawing. Sample a random
  index below the remaining count. An ordinary draw spends one count before swapping
  the pick with the card at the resulting count. A Luck draw skips that first decrement.
  Both paths then spend one count. If a Luck draw itself reset the shoe, use the last
  valid slot rather than indexing past the end. The RNG remains NVForever's; this
  reproduces draw rules, not the original random stream (B:81–84 Shuffle, 1291–1316
  InitCasinoData, 3334–3409 DealCard).
- **Luck** (B:3050 Create, 3334–3409 DealCard, 3667–3692, 3745, 3804–3807 DoClick;
  U:2421–2424 DoIdle): above 5 favors player draws; below 5 favors the dealer.
  Sample the distance from 5 in indices, with replacement. Only the second cards,
  hits and doubles qualify; split replacements and both first cards are ordinary.
  Stacks and co-op replay override draws, and the host deals at neutral Luck.
  - For totals above 9, prefer the highest sum no greater than 21. Value a candidate
    ace at 11 if it fits, otherwise 1; do not revalue an ace already held for scoring.
  - At 9 or less, track distances below 21 and 11, both initialized to the hand
    total. Prefer the 21 pick within three; otherwise take the 11 pick only if its
    distance is smaller and below two. Only strict improvements replace a pick;
    both start at the first sample.
- **Betting**: the bet starts at the table's minimum and moves by the steps of §5 between
  the minimum and the smaller of the maximum and the chips carried. The bet is taken from
  the chips as the cards are dealt [hypothesis].
- **The deal**: the shoe generates dealer, player, dealer, player (B:565–592
  DealHand). The dealer model's first slot is face down, the second face up
  [observed: `Dealer_01`, `Dealer_02`]. The animation, stacked test aids and shared
  seat logs retain player, dealer up, player, dealer hole order; the renderer maps
  the hole to the first model slot (`blackjack_view.rs`, `dealer_face_slot`).
- **A natural**: an ace and a ten-card in the first two. Either natural settles
  immediately, before actions; both push. The player's profit is the integer part of
  stake × casino ratio + 0.51, so a five-chip natural at 3:2 profits eight chips
  (U:2045–2059, 2459–2491 DoIdle).
- **The player's choices** [documented: the menu's six buttons, `BJM_Hit` …
  `BJM_Stay_Exit`, and their comments "P:" (play) / "D:" (deal)]:
  - Hit: one more card. Stop at 21 or seven cards (B:3667–3715 DoClick).
  - Stay: the hand stands.
  - Double Down: on a hand's first two cards [hypothesis], the bet doubled (the chips
    taken), one card, then the hand stands.
  - Split: a same-rank pair becomes two hands, each with the bet and a replacement,
    once only. DoClick checks the **first** replacement hand for both blackjack
    results. If it makes 21, both pay immediately (second profit uses +0.5);
    if only the second makes 21 it remains playable and has no bonus. This quirk
    is inferred from source and not confirmed in live play (B:616–655 CanSplitHand,
    3804–3824 DoClick; U:2199–2209, 2446–2488 DoIdle).
  - Switch Hands: after a split, play the other hand [hypothesis: by the name; NVForever
    lets it move to the other hand while that one has not stood].
  - Surrender: on the first two cards of an unsplit hand, lose half the bet rounded
    up (U:2468–2475 DoIdle).
- **The dealer** hits to 17. At 17, a hit-soft-17 table hits on **any** ace,
  including A, 6, 10. Stop after seven cards. No draws against only busts,
  surrender or an immediate blackjack (U:2387–2428 DoIdle).
- **Paying**: a hand over the dealer's (or with the dealer bust) wins its bet; equal is a
  push; lower loses.

## 4. Winnings and bans

[documented] GetCasinoWinningsLevel reports the player's casino level to scripts,
and GetCasinoWinningStage supplies the same value to dialogue conditions
([GECK](https://geckwiki.com/index.php/GetCasinoWinningsLevel)). The public
[Stewie changelog](https://www.nexusmods.com/newvegas/mods/66347?tab=logs) documents
a 9.45 correction so No Casino Bans does not report the banned stage through
GetCasinoWinningStage. That behavior is distinct from a provider version number.

[observed: original FNV 1.4.0.525 + Stewie's Tweaks v1005 + JIP LN 57.3, two-pass
capture toggling `bNoCasinoBans` under `[Tweaks]` between `0` and `1` (2026-11-22)]
With `bNoCasinoBans = 0`, `GetCasinoWinningsLevel` (`0x125C`) returned `0 -> 0`,
`1250 -> 2`, `2500 -> 4`, `3500 -> 4` at Vikki & Vance (`max_winnings = 2500`),
`0 -> 0`, `5000 -> 4` at Atomic Wrangler (`max_winnings = 5000`), and `10000 -> 4`
at The Tops (`max_winnings = 10000`). With `bNoCasinoBans = 1`, it returned
`0 -> 0`, `625 -> 1`, `1250 -> 2`, `1875 -> 3`, `2499 -> 3`, `2500 -> 3`,
`3500 -> 3` at Vikki & Vance, `5000 -> 3`, `6000 -> 3` at Atomic Wrangler, and
`10000 -> 3` at The Tops — directly observing both the `4 -> 3` replacement and the
quarter boundaries (`1/4`, `2/4`, `3/4`, `4/4` of `max_winnings`).
`GetCasinoWinningStage` (`0x1262`) is a condition-only command in the original game
(direct script calls crash `FalloutNV.exe`), so dialogue condition evaluation shares
the same `4 -> 3` clamp (`[observed]` on `GetCasinoWinningsLevel` + `[documented]`
Stewie's Tweaks 9.45 changelog for `GetCasinoWinningStage`).

[design] Stored net and the highest reward reached are distinct. Neither is erased by
the No Casino Bans option. The script level follows current net, so losses may lower
it without taking rewards away. No Casino Bans caps the visible level at three.

[documented] `SetCasinoWinningsLevel casino level` sets a casino's winnings
level, with an integer parameter in 0..4. Source:
[GECK](https://geckwiki.com/index.php?title=SetCasinoWinningsLevel).

[observed: original FNV 1.4.0.525 + xNVSE 6.4.9 + JIP LN 57.3 + Stewie's Tweaks v1005,
two-pass `bNoCasinoBans` 0 vs 1 live capture (2026-11-22, #3474)] On an untouched casino
(Atomic Wrangler at `0` winnings, never entered in the player's casino list),
`SetCasinoWinningsLevel` 1..4 is a no-op (both `GetCasinoWinnings` and
`GetCasinoWinningsLevel` remain `0`). On an already-tracked casino (The Tops,
`max_winnings = 10000`, after `SetCasinoWinnings 10000`), `SetCasinoWinningsLevel 2`
sets net winnings to `5000` (`level * max_winnings / 4`) and level to `2`, and
`SetCasinoWinningsLevel 4` sets net winnings to `10000` and level to `4` (read as `3`
under `bNoCasinoBans = 1`).

[design] Engine design choice: source-name calls return `0`, treat an untouched casino
as a no-op, and on a tracked casino update both saved standing and net earnings to
`level * max_winnings / 4` (using the effective session max winnings). Subsequent rounds
advance only the reward record monotonically. Invalid casino forms, missing arguments,
nonfinite numbers and nonintegral/out-of-range levels fail with an engine error without
changing casino state. Native invalid-input behavior and interaction with the original
game's quest scripts remain unobserved. Source-name admission does not admit native
numeric encoding.

- The player's earnings at each casino are kept with the game: the net chips won there
  over every round [documented: GECK wiki SetCasinoBan, GetCasinoWinnings].
- A casino bans the player when the earnings reach its max winnings: the winnings level is
  then 4, and the menu does not open [documented: GECK wiki GetCasinoBan, SetCasinoBan,
  GetCasinoWinningsLevel (0–4)].
- Levels 1 to 3 come at a quarter, a half and three quarters of the max winnings, and
  level 4 at max winnings [observed: 2026-11-22 live capture across Vikki & Vance
  (625/1250/1875/2500), Atomic Wrangler (5000), and The Tops (5000/10000)].
- On first reaching a new reward tier, or a new enabled ban at tier four, the menu
  stops accepting actions and closes after payout and collection. Returning to an
  already awarded tier does not close the menu (U:2265–2281 DoIdle).

### The winnings quest (comps)

- Each casino's DATA names its winnings quest (`casino_winnings_quest`): Gomorrah
  `vCasinoCompsGomorrah` 0x001607FF, The Tops `vCasinoCompsTheTops` 0x00145F88, the
  Ultra-Luxe `VCasinoCompsUltraLuxe` 0x00160301, Vikki & Vance `vCasinoCompsVikkiAndVance`
  0x00161E96, the Atomic Wrangler `vCasinoCompsAtomicWrangler` 0x001614E9 [observed:
  `fnvtool esm decode` of the five CSNO records].
- Each quest's script gives the comp of each level once: on `GetCasinoWinningsLevel` 1, 2,
  3 and 4, with its own `smallfry`, `bigwinner`, `whale` and `banned` flags, it adds the
  floor manager's Dialogue package (target the player, topic GREETING), whose GREETING
  lines of the quest are conditioned on `GetCasinoWinningStage` == the level; the Atomic
  Wrangler's adds the items itself [observed: decompiled SCPT 0x001614D4, 0x001607FE,
  0x00145F89, 0x00161E90, 0x00161510].
- The comp lines' end scripts set `bFloorManagerIncoming` to 0 and **stop** their quest
  (`StopQuest`; the Ultra-Luxe's three, Gomorrah's four, The Tops' first two; Vikki &
  Vance's lines too). No script in FalloutNV.esm starts any of the five again, sets
  `bFloorManagerIncoming` to 1, or starts the Atomic Wrangler's and Vikki & Vance's at all
  (neither is Start Game Enabled) [observed: every decompiled unit searched for
  StartQuest/StopQuest of the five, #7219].
- The game starts the casino's winnings quest on leaving for a new reward
  (U:1949–1955, 2265–2281 DoIdle). NVForever requests that start at settlement
  (`fnv_game::casino::settle_round`), before the menu returns control to the world.

## 5. The menu (`menus\black_jack_menu.xml`)

- The information box: as the lockpicking menu's (400 × 175, the bracket of lines, three
  rows in font 7 at 35, 80, 125) [documented]: the bet, the chips and the casino's
  winnings, with the casino's FULL name; the titles are set in code. NVForever's titles
  are its own words, "Your bet:", "Your chips:" and "Won at <casino>:" [design, #4495: in
  place of the titles read from the original's screen].
- Six buttons, right-aligned 50 in from the right, under each other [documented], each its
  label and its key [observed: "Hit F)", "Double Down W)", "Split E)", "Switch Hands Q)",
  "Surrender S)", "Stay R)"; keys documented: `_PCButton_F/W/E/Q/S/R`]. While betting the
  same six buttons are [documented: the comments]: (none, hidden), Deal, Increase Bet,
  Decrease Bet, Max Bet, Exit Game [the words: hypothesis from the comments].
- Where the buttons stand: the file puts them 144 above the box's top; on the screenshot
  the first is about 536 interface units down the screen and the six are about 51 apart
  [observed]. NVForever follows the screenshot.
- The status line: font 7, right-aligned with the buttons, 10 down the main rectangle
  [documented], for the result of a hand [documented: "Display Message for win, lose,
  ect.."; the words are NVForever's (hypothesis)].
- A choice that does not apply is not drawn [hypothesis: on the screenshot all six are
  drawn at a fresh hand of 2 and 4 — a split pair — so dimmed ones cannot be ruled out].
- Increases add 1, 5, 10, 25, 100 or 500 at thresholds 10, 40, 100, 400 and
  1500. Decreases go to the preceding multiple, using the smaller step at a
  boundary (B:3762–3780, 3832–3849 DoClick).
- The first time the menu opens the help message `HelpBlackjack` (0x00172094, "Message
  Box, Auto Display") comes up over it, as lockpicking's [observed: the flags; hypothesis:
  shown once per game].
- Esc leaves while betting [design]; in a round it does nothing.

## 6. The table on the screen

- The table: the casino's MOD3 model (`NV_Blackjack-Table<x>.NIF`): the felt with the
  casino's name and rules, the rail, the chip tray, the shoe (`Deck`) at (6.08, −13.61) and
  three point lights (`Omni01`–`03`) [observed: the file's nodes].
- The cards: `NV_Blackjack-Dealer.NIF` (`Dealer_01`–`07`), `-Hand1.NIF` (`Hand1_01`–`07`)
  and `-Hand2.NIF` (`Hand2_01`–`07`), every card at the shoe until its sequence moves it:
  `Hand1_0n` (0.63 s) deals the player's n-th card, `Dealer_0n` the dealer's,
  `Dealer_Reveal` (0.63 s) turns the hole card (NVForever plays it in 0.35 s, then waits
  0.65 s before the dealer draws or the result shows [design]), `<x>_Discard` (1.3 s) sweeps a hand away;
  the table's `Players_Discard` and `Dealers_Discard` move the shoe [observed: the files'
  sequences and text keys]. A card's face is the shape `<name>:n`, its back the shape under
  `<name>_Back`, its shadow `<name>_Shadow` [observed: the names]; NVForever puts the card's
  face picture on the face shape [hypothesis: the face shapes are textured with a stand-in].
- Each sequence keeps every other card where the earlier ones left them [hypothesis: each
  `_0n` sequence holds all seven cards; NVForever poses the cards dealt so far at the end
  of their own sequence].
- The chips: `NV_Blackjack-Chip_001/005/010/025/100.NIF` [observed: the CSNO model list].
  Each is a column about 1.7 across and 2 high whose top lies just under the felt, each
  value at its own place on the table (`Chips_1` at (−9.93, 0.25, −2.14), `Chips_25` at
  (−14.1, −3.81, −2.14)) [observed: the files' nodes and bounds]: the original places them
  itself. NVForever draws each chip of the bet as its value's model squeezed to 0.3 high,
  stacked by value on the spot `Chips_1` marks, beside the player's cards where the
  screenshot has the bet [hypothesis].
- The table's two green arrows (`Hand1_Arrow:0`, `Hand1_Arrow:0@#2`) show only after a
  split, at the hand being played [hypothesis: the screenshot of an unsplit hand shows
  none].
- The camera: from the player's side, looking down at the felt so that the dealer's cards
  are at the top and the player's at the bottom, as on the screenshot [design: fitted].
- Sounds [observed: SOUN records named for it; design: which event each is for]:
  `GAMEBlackJackCardDeal`, `…CardFlip`, `…CardShuffle`, `…CardCollect`,
  `…CardCollectDealer`, `…IncreaseBet`, `…DecreaseBet`, `…Win`, `…Lose`.

### 6.1. Immersive Blackjack

Turn on **Immersive Blackjack** (`tweak-immersive-blackjack`, off by default) under
**Tweaks > Menus > Terminals and Minigames**. This changes the presentation at a
placed solo table. Shared games and games without a usable world table keep the
original view.

| At the table | Controller | Keyboard |
| --- | --- | --- |
| Switch between seated first person and over the shoulder | Toggle POV (LB) | Middle mouse |
| Look around | Right stick | I, J, K, L |
| Inspect the active hand | Hold D-pad down | Hold down arrow |
| Inspect the dealer's cards | Hold D-pad up | Hold up arrow |

Release to return to the action. Each visit starts in first person. The controller follows Toggle POV unless it conflicts with a table action, in which case LB switches views. F stays Hit. The corner
prompts use the usual blackjack controls. **Blackjack Hand Total** still controls
the running total. The compact display counts only landed, visible cards. The
camera, hands, chips and sounds follow the existing deal and settlement events,
not another simulation. The casino's ambient sound and music continue.

If you sit down before activating the table, the camera, hands, cards and chips
follow your stool. The dealer stays behind the chip tray. Closing the game
returns you to the same stool. Standing players still use the default table view.

The dealer reaches before each card leaves the shoe. The fingers follow the
card's near edge for the push, then release it. The other hand turns the hole
card. These movements fit inside the existing deal and reveal times. A split
moves a card already on the felt and does not trigger another reach.

The renderer poses the equipped Courier and uses temporary dressed figures for
supported dealers and eligible nearby gamblers. They have no AI, inventory, bets
or cards. Missing outfits or compatible idles can leave a seat empty. Base-game
casino dealers have assignments or cosmetic stand-ins; the Sierra Madre's
holograms and mod-added dealer types have no assigned animation here.

## 7. Open questions for the owner

- The deal-phase button words, the status lines and the refusals (screenshots of a fresh
  table, a win, a loss, a push and a bust would settle them).
- Whether the second split hand behaves exactly as inferred in §3, and which
  choices are hidden or dimmed.

## Wave 6D-9 Live Observation (2026-11-25)

- **Casino winnings levels, quarter thresholds, untouched no-op & invalid-arg safety** [observed 2026-11-25, Fallout: New Vegas 1.4.0.525 (`040020D0`) + `xNVSE 6.4.9` + `JIP LN NVSE 57.30 (5730)` + `JohnnyGuitarNVSE 528`, 10 official base masters, `GSDocMitchellHouse` (`0x00103DF9`), isolated clean-room staging (read-only `PrintToConsole`; zero writes to game install or Saves), catalog `tools/capture/nvse/catalogs/wave6d9_dialogue_quests_containers_barter.json`; no DLL, PDB, or third-party source consulted, probe `w6d9_43_casino_winnings_level_and_jg_winnings`: `PROBE|w6d9_43_casino_winnings_level_and_jg_winnings|init(0,0)|ulUnt=0|q(0,1,2,3,4)|neg(w=-100,l=0)|slv2(w=1250,l=2)|bad(l5=2,nc=2)`]: confirms quarter thresholds on Vikki & Vance (max 2500: `624->0, 625->1, 1250->2, 1875->3, 2500->4`), confirms `SetCasinoWinningsLevel` on an untouched casino is a no-op (`ulUnt=0`), confirms negative winnings store verbatim (`neg(w=-100,l=0)`), confirms tracked `SetCasinoWinningsLevel 2` sets earnings to `1250`, and confirms level `5` and non-casino forms do not abort (`bad(l5=2,nc=2)`).
