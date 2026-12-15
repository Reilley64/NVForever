# Roulette (the casino tables)

The original's roulette minigame: a roulette table of the Strip's casinos opens a menu
where the player bets the casino's chips on a double-zero wheel. Rules:
`fnv_game::roulette`; what the casino games share (the casino record, earnings, levels,
the ban): `fnv_game::casino`; the menu: nvf-play `roulette.rs`; the table, the wheel and
the chips: nvforever `roulette_view.rs`.

Sources: FalloutNV.esm (the CSNO records, the tables' scripts, the SOUN and MESG records),
`menus\roulette_menu.xml`, the models in `meshes\terminals\nv_roulette\` and their
textures, the GECK wiki (owner's export) and the owner's two screenshots of a table at The
Tops (2026-10-16, a console copy of the game: betting, and the wheel turning; kept
privately). The rules below also use the read-only fnv_decomp comparison at `2b07cb3e`.
Line references are to `src/fallout/interface/menus/roulettemenu.cpp` unless otherwise
noted. Blackjack: blackjack.md.

## 1. Opening it

- Each casino's roulette table is an activator whose script runs, on activation by the
  player, `ShowRouletteMenuParams <casino> 1 200 0`, or a message instead while the
  casino's winnings quest has `bFloorManagerIncoming` (the Atomic Wrangler: `banned`)
  set [observed: decompiled scripts `RouletteTableTheTopsScript` 0x0014C137,
  `GomorrahRouletteTableSCRIPT` 0x00161E42, `RouletteTableUltraLuxeScript` 0x001614D7,
  `RouletteTableAtomicWranglerScript` 0x0016150E, `VikkiAndVanceRouletteTableSCRIPT`
  0x0016206E]. Activated by anyone else the table plays its `Forward` group.
- `ShowRouletteMenuParams casino [minBet] [maxBet] [maxWinnings]` (srmp, 0x1256) opens the
  roulette menu for a casino form [documented: GECK wiki ShowRouletteMenuParams; opcode:
  script-functions-catalogue.md]. Every table passes min 1, max 200, max winnings 0
  [observed: the five scripts]; 0 is the casino's own max winnings [hypothesis].
- The player needs at least the minimum in the casino's chips and must not be banned
  (`fnv_game::casino::opening` plus the table minimum; `RouletteMenu_Create`:1416–1444).
  Otherwise a corner message says why [design: the words are NVForever's].
- It is a menu: the world and the game clock stand still (`PlayState::Menu`), menu code
  1082 to scripts (`RouletteMenu` in `fnv_ui::value::MENU_CLASSES`) [documented: GECK wiki
  MenuMode].
- Placed tables: The Tops (0x0011ED93 in `TOPSCasino`), Gomorrah (3), the Ultra-Luxe (4),
  the Atomic Wrangler and Vikki & Vance [observed: `fnvtool world refs --interiors`].

## 2. The casino record (CSNO)

As blackjack.md §2, and [observed: all five casinos]:

| Field | Meaning |
|---|---|
| DATA 40, u32 | max winnings (The Tops 10000, Gomorrah 9000, Ultra-Luxe 15000, Atomic Wrangler 5000, Vikki & Vance 2500) |
| DATA 44, FormID | the casino's chip (CHIP), staked and paid at the table |
| MOD4 | the roulette table's model: `terminals\NV_Roulette\NV_Roulette-Table<x>.NIF` (`x`: none for The Tops, `G`, `U`, `A`, `V`) |
| MODL (7th) | `terminals\NV_Roulette\NV_Roulette-Chip.NIF` |

## 3. The wheel and the bets

- **The wheel**: 38 pockets, 1 to 36, 0 and 00 [documented: the help message
  `HelpRoulette` 0x00172095]. Their order round the wheel: the number strip
  `textures\terminals\nv_roulette\nv_roulette03.dds` (2048 × 128, 38 equal cells) holds,
  from its left edge, 35 23 4 16 33 21 6 18 31 19 8 12 29 25 10 27 00 1 13 36 24 3 15 34
  22 5 17 32 20 7 11 30 26 9 28 0 2 14 [observed: the picture]: the American wheel's
  order. Red: 1 3 5 7 9 12 14 16 18 19 21 23 25 27 30 32 34 36 [observed: the strip and
  the felt].
- **Draw**: choose the animation, then draw one pocket (0–37, with 37 meaning 00).
  Luck is read as an integer on entry but never changes the draw or the pay table
  (`RouletteMenu_Create`:1443, `SpinWheel`:128–148, `DoIdle_007bd2a0`:2663–2800).
- **The bet points**: `nv_roulette-points.nif` has 144 nodes `A01`–`F24` in a grid
  (columns 2 apart along X from −24 to 22, rows 2.67 apart along Y from −2.67 to 10.67)
  and 15 nodes `S01`–`S15` around it [observed: the file's nodes]. Read against the
  felt and checked against `PrepareBetTiles`:1817–2118:
  - even columns (`02` … `24`, X −22 … 22) are the twelve columns of numbers, odd ones the
    lines between them, column `01` the line along the zeros;
  - rows `B`, `D`, `F` the three rows of numbers (1 4 7 … nearest the player, 3 6 9 …
    farthest [observed: the felt]), `C` and `E` the lines between them, `A` the near edge;
  - on a number: straight-up; on a line between two numbers: split; where four meet:
    corner; on the near edge a street (on a column) or a six line (on a line);
  - along the zeros: splits 0-1 (`B01`) and 00-3 (`F01`), baskets 0-1-2 (`C01`), 0-00-2
    (`D01`) and 00-2-3 (`E01`), the top line (`A01`);
  - `S01` 00, `S02` the 0-00 split, `S03` 0 (beyond the zeros); `S04`, `S07`, `S10` the
    dozens; `S05` 1-18, `S06` even, `S08` red, `S09` black, `S11` odd, `S12` 19-36 (in the
    felt's order "1 to 18, EVEN, ◆, ◆, ODD, 19 to 36" [observed: the screenshot]);
    `S13`–`S15` the columns' "2 to 1" at the far end.
  The help message lists exactly these kinds: straight-up, split, street, six line,
  corner, basket (the three), top line; 1-18/19-36, red/black, even/odd, dozens, columns
  [documented].
- **Outside bets**: both zeros look green but 0 wins even, red and third column;
  00 wins odd, black and first column. The game uses pocket numbers for parity and
  columns, and alternating positions from the right of the strip for colour. Neither
  zero wins a dozen or high/low (`DoIdle_007bd2a0`:2681–2775).
- **Payouts**: return the stake plus the bet type's odds: straight-up 35:1, split
  17:1, street or basket 11:1, corner 8:1, top line 6:1, six line 5:1, dozen or
  column 2:1, other outside bets 1:1. Extra winning pockets do not lower the odds
  (`PrepareBetTiles`:1825–2112, `DoIdle_007bd2a0`:2776–2783).

## 4. A round

- **Betting**: start each round at the minimum. Increase adds 1 below 10, 5 below
  40, 10 below 100, 25 below 500 and 100 thereafter. Decrease rounds down to the
  previous step (e.g. 48 → 40). The next bet cannot exceed the remaining chips or
  the unused part of the table limit. Play up to ten distinct spots; remove a bet
  before changing it. A full layout sets the next bet to zero; after removal use
  Increase to resume (`RouletteMenu_Create`:1438–1444, `HandleRouletteInput`:381–514,
  `roulettemenu_ctx_variant.cpp` `SetBet`:772–829, `DoIdle_007bd2a0`:2821–2832).
- **Finish Bet** spins: NVForever reserves the stakes from inventory, then pays
  winners after 9.83 s (§6). The chips row shows the pre-spin balance until settlement.
  Vanilla tracks the balance locally and reconciles inventory on exit
  (`DoIdle_007bd2a0`:2567–2595,2782–2786).
- **Earnings and bans**: each spin's net goes to `fnv_game::casino::settle_round`.
  After showing the result, close on a newly reached reward tier, a new ban or a
  balance below the table minimum. Returning to a previously awarded tier does not
  end play (`DoIdle_007bd2a0`:2834–2851,2933–2942).
- **Leaving** (Exit) takes the bets on the table back; it is not offered while the wheel
  turns [observed: Exit dimmed on the screenshot of the turning wheel].

## 5. The menu (`menus\roulette_menu.xml`)

- The information box: 400 × 150, 10 in from the main rectangle's left and bottom, the
  bracket of lines, four rows in font 7 35 apart: the bet, the bets on the table, the
  chips and the casino's winnings [documented: `ROM_InfoRect`, its four displays].
  NVForever's titles are its own words, "Your bet:", "On the table:", "Your chips:" and
  "Won at <casino>:" [design, #4495: in place of the titles read from the original's
  screen].
- Six buttons right-aligned 50 in from the right: Place Bet (W), Remove Bet (F), Finish
  Bet (S), Decrease Bet (Q), Increase Bet (E), Exit (R) [documented: the order and
  `_PCButton_*`; observed: the words]. The file puts them 144 above the box; the
  screenshots show the first about 606 down the screen, 52 apart [observed]. NVForever
  follows the screenshots.
- Dimmed: Remove Bet and Finish Bet with nothing on the table; all six while the wheel
  turns [observed: the screenshots]. Place Bet where the bet cannot go, Decrease and
  Increase at the limits [design].
- The status text (`ROM_StatusText`, font 7, at the top left): "Bet: …" and "Payout: …"
  [observed: on the betting screenshot, with nothing after them]. NVForever fills them
  for the point under the marker ("Bet: Split 17-20", "Payout: 17 to 1"), and puts a
  refusal or the spin's result there [hypothesis].
- The help message `HelpRoulette` (0x00172095, Message Box, Auto Display) comes up the
  first time the menu opens, as lockpicking's [observed: the flags; hypothesis: once per
  game].
- Keys besides the file's: the arrow keys move the marker to the next bet point that way,
  the mouse moves it to the point under the pointer, a left click places a bet there and
  a right click removes it, Esc and Tab leave [design].
- Sounds [observed: SOUN records named for them; design: which event each is for]:
  `GAMERouletteValidBet` as the bet changes, `…IncreaseBet` when placed, `…DecreaseBet`
  when taken back, `…InvalidBet` when refused, `…Spin` as the wheel turns and `…Win`
  on a positive net.

## 6. The table on the screen

- The table: the casino's MOD4 model: felt, wheel (`Roulette_Wheel`, in `Wheel_Housing`),
  ball (`Ball`, under `Point01`), three point lights (`Omni01`–`03`, under the camera) and
  a camera `Camera01` aimed at `Camera01.Target` [observed: the file's nodes]. The felt's
  picture differs by casino (`nv_roulette02<x>.dds`).
- `Spin_1`, `Spin_2`, `Spin_3` (9.83 s each) move `Point01`, `Ball`, `Roulette_Wheel`,
  `Wheel_Housing`, `Camera01.Target` and `Camera01`: the wheel turns, the ball runs round
  and drops into a pocket, the camera flies from over the felt to the wheel (the second
  screenshot) [observed: the sequences]. The camera's path is an `NiLookAtInterpolator`
  (a position path, aimed at the target node), read for its position (`fnv_nif::anim`).
  NVForever plays one of the three at random (`SpinWheel`:128–131).
- In a given sequence the ball comes to rest at one place on the wheel, so the wheel is
  turned about its axis by the angle that brings the spun pocket under the ball
  [hypothesis]. The pocket angles: the strip's U runs once round the wheel's shape,
  angle = −15.33° + 360° × U about the shape's Z [observed: `fnvtool nif decode`, vertex
  angle against U].
- The camera's view is 34.5° high (its NiCamera frustum, ±0.311 at a near plane of 1)
  [observed]; betting, the camera stands where the file puts it, looking down the felt
  from the player's side.
- The bet points are placed with the table's origin [hypothesis: the points model has no
  place of its own in the CSNO record]; the marker is `nv_roulette-bet.nif`
  (`Bet_Selector`, a ring; `Bet_Invalid` where the bet cannot go [hypothesis: by the
  names]); the bets are stacks of `nv_roulette-chip.nif` [design: the height by the chips
  the amount takes in 100s, 25s, 10s, 5s and 1s].
- Not built: the dealer at the table, the chips' colours by amount, the dealer's chip
  rake (`meshes\animobjects\nv_roulette_dealerchips.nif`), the challenge
  `ChallengeRouletteSCRIPT` (its trigger is not read).

## 7. Tests

- `fnv_game::roulette` and `fnv_game::casino` unit tests: the strip, every bet point, the
  payouts including the two greens, placing, limits and paying. The play menu test
  checks that a reward waits for the result and ignores input during that time.
- Smoke `roulette` (tools/smoke/scenarios/): The Tops' table activated with 500
  chips, the help the first time, 25 on 17 and 10 on red, the ball made to stop in 17;
  screenshots of the help, the bets, the wheel turning and the result.
- Smoke `roulette-zero-reward`: 50 on red, 100 on 0 and 50 on the third column.
  A forced 0 nets 3,650 at The Tops and closes for the first reward without a ban.
- Test aid `NVF_PLAY_TEST_ROULETTE` (nvf-play `roulette.rs`).

## 8. Open questions for the owner

- The words of the status line and the refusals (screenshots of a win, a loss and a
  refused bet would settle them).
