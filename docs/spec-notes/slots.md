# Slot machines (the casinos' one-armed bandits)

The original's slot machine minigame: a slot machine of the Strip's casinos opens a menu
where the player bets the casino's chips on three reels. Rules: `fnv_game::slots`; what
the casino games share (the casino record, earnings, levels, the ban):
`fnv_game::casino`; the menu: nvf-play `slots.rs` (drawn flat, §6).

Sources: FalloutNV.esm (the CSNO records, the machines' scripts, the SOUN and MESG
records), `menus\slot_machine_menu.xml`, the models in `meshes\terminals\nv_slotmachine\`
and the textures in `textures\terminals\nv_slotmachine\`, the GECK wiki (owner's export).
Behavior references below are to `SlotMachineMenu` in
`src/fallout/interface/menus/slotmachinemenu.cpp` (fnv_decomp 2b07cb3e).
No screenshot of the original's slot menu was at hand. Blackjack: blackjack.md;
roulette: roulette.md.

## 1. Opening it

- Each casino's slot machine is an activator whose script runs, on activation by the
  player, `ShowSlotMachineMenuParams <casino> 1 <max> 0`, or a message instead while the
  casino's winnings quest has `bFloorManagerIncoming` (the Atomic Wrangler: `banned`)
  set [observed: decompiled scripts `SlotMachineTheTopsScript` 0x00144F31 (The Tops, max
  75), `vGomorrahSlot01Script` 0x00139FE1 (Gomorrah, 60), `SlotMachineWranglerScript`
  0x00161511 (the Atomic Wrangler, 40), `vVikkiVanceSlotScript` 0x0016318E (Vikki &
  Vance, 25)]. Vikki & Vance's script tests Gomorrah's quest and shows no message
  [observed]; NVForever runs the scripts as they are. No slot machine activator names the
  Ultra-Luxe [observed: the ACTI records named `*Slot*`: vTopsSlot01, vGomorrahSlot01,
  vWranglerSlot01/02, vVikkiAndVanceSlot01/02].
- `ShowSlotMachineMenuParams casino [minBet] [maxBet] [maxWinnings]` (sslmp, 0x1252)
  displays the slot machine menu; the player must meet the casino's requirements: its
  chips carried, not banned [documented: GECK wiki ShowSlotMachineMenuParams]. A
  `maxWinnings` of 0 is the casino's own (as roulette.md §1) [hypothesis]. Left out, the
  bets are 1 to 75 [hypothesis: The Tops' script's].
- Refused, a corner message says why (`fnv_game::casino::closed_line`) [hypothesis: the
  words are NVForever's].
- It is a menu: the world and the game clock stand still (`PlayState::Menu`), menu code
  1080 to scripts (`SlotMachineMenu` in `fnv_ui::value::MENU_CLASSES`) [documented: GECK wiki
  MenuMode].
- Placed machines: seven `vTopsSlot01` in `TOPSCasino` (0x0015CBDC, 0x0016546A …),
  Gomorrah's, the Atomic Wrangler's and Vikki & Vance's [observed: `fnvtool world refs`].

## 2. The casino record (CSNO)

As blackjack.md §2, and [documented: schemas/fnv/objects.json CSNO, from xEdit;
observed: the five casinos]:

| Field | Meaning |
|---|---|
| DATA 8, 7 × u32 | the reel stops: how many of the reel's stops show each symbol, 1 to 6 and W (the seventh). "The "W" or winning symbol is #7. The total number of stops on a slot machine reel must equal 14" [documented: GECK wiki GetCasinoReelStops]. Every casino: 2 2 2 2 2 2 2 [observed] |
| MOD2 | the machine's model: `terminals\NV_SlotMachine\NV_SlotMachine-Minigame.NIF` (The Tops, the Ultra-Luxe), `…-Minigame-Gom.NIF` (Gomorrah), `…-Minigame-Generic.NIF` (Vikki & Vance, the Atomic Wrangler) |
| ICON × 7 | the symbols' pictures, in the order of the reel stops: `NV_SlotMachine-Symbol1`, `2`, `3`, `4`, `6`, `7`, `5.dds` [observed: all five casinos] |

- The pictures [observed: the textures, 256 × 128 each]: Symbol1 a bell, 2 a BAR, 3 a
  seven, 4 a lemon, 5 cherries, 6 grapes, 7 an orange. With the ICON order the reel
  symbols are: 1 bell, 2 BAR, 3 seven, 4 lemon, 5 grapes, 6 orange, W cherries.

## 3. The reels and the payouts

- **Reel construction** (`SetupActiveReels`, lines 1946–2017): the 14 counts in
  total produce 28 entries. In successive passes, each kind with stops remaining
  contributes a pair of consecutive codes. The counter starts at zero each pass
  and advances once for a skipped kind, twice for a pair. NVForever rejects totals
  other than 14 before seating the player. The opening line is 0, 2, 4.
- **Faces** (`SwapFrontfacingTextures`, 1833–1858): even codes 0 through 12
  select the seven ICON pictures in order. Odd codes are separators (SymbolS),
  not symbols; a triple of blanks loses. The display repeats these 14 faces twice
  (§6). Both displays and settlement use the final face codes, not draw indices.
- **Selection** (`SelectSpinResults`, 410–423; `DoClick`, 2276–2284): draw three
  independent indices below twice the number of nonzero kinds **minus one**.
  With the shipped records, only entries 0–12 can be drawn directly. This range
  is the best reading of the reconstruction (the selector is marked GUESS and
  its callers consume a result despite its void declaration).
- **Luck** (`Create`, 875; `AdjustReels`, 2094–2232): a roll from 0 through 99
  plus 10 × |integer Luck − 5| must exceed 100. Above 5, a miss without a pair
  retries from scratch, including the gate. An even pair (including two cherries)
  becomes a triple if the squared code gap is at most Luck. One cherry can align
  the other faces within Luck, without changing the prize; the middle-cherry case
  compares the left face to itself. Below 5, one or two cherries turn into blanks;
  triples advance to a blank or wrap to three bells if the original code was ≥6.
  Re-evaluate the resulting line. On the shipped draw table, 475 of 2,197 lines
  pay before adjustment. The gate can spoil 471 wins or complete 90 of 198
  non-paying pairs; 1,524 lines qualify for a high-Luck retry.
- **Payline** (`InterpretSpin`, 101–123; `Update`, 1379–1437): count cherries
  anywhere, not just from the left. A win adds the full multiple of the bet,
  a loss subtracts one bet. The menu's payout list follows the actual awards,
  not the cabinet artwork (which shows 80 and 160 for the last two fruit triples).

  | Line | Net stakes |
  |---|---:|
  | three bells | +10 |
  | three BARs | +20 |
  | three sevens | +30 |
  | three lemons | +40 |
  | three grapes | +60 |
  | three oranges | +100 |
  | one cherry | +2 |
  | two cherries | +5 |
  | three cherries | +10 |
  | anything else | −1 |

## 4. A spin

- **Betting** (`DoClick`, 2286–2346): increase by 1/5/10/25/100 at boundaries
  10/40/100/500, decrease to the preceding multiple, clamp to the machine and
  chips carried. Bet Max sets the largest affordable bet without spinning.
  When a loss makes the current bet unaffordable, reset to the minimum (1 at
  the shipped machines; `Update`, 1482–1487).
- **Spin** leaves the chips alone until settlement and turns the reels as the reel models'
  `Forward` clip does (`nv_slotmachine-reel01..03.nif`, 30 frames a second, 4.37 s, all
  three alike but for the stop): still for 0.5 s, then all three at one even speed
  (about 386 degrees a second), the left reel stopping after 2 whole turns at 2.367 s
  (frame 71), the middle after 3 at 3.300 s (frame 99), the right after 4 at 4.233 s
  (frame 127); each runs on 5 degrees past its stop in 2 frames and is back on it 2
  frames later [observed: fnvtool nif decode, the `Cylinder0n` rotation keys; hypothesis:
  the turn is even, the quadratic keys' tangents being the turn's own size]. Then the
  line is paid (§3) and the result shows for 2 s [design].
- **The pull sound holds the stops**: `sfx_slots_pulllever.wav` (GAMESlotsPullLever,
  4.78 s, 44.1 kHz stereo) has the lever at about 0.17 to 0.45 s and three loud clunks at
  about 2.375, 3.315 and 4.255 s, each led by a softer click 0.05 to 0.1 s before
  [observed: the sound's loudness in 5 ms steps]: the reel models' stops, within a frame.
  There is no SOUN for a single reel's stop [observed: the GAMESlots* and EMTSlots*
  records]. NVForever starts the pull sound and the spin on the same frame, so the reels
  stop on the clunks, and pays the line and plays the result sound (§5) at the reel
  clip's end, 4.367 s (frame 131), the right reel back on its stop: the result sounds are
  loud from their first frame and would cover the right reel's clunk (loudest 4.255 to
  4.39 s) if they started on the stop [design]. The result sounds run 1.32 s (lose), 2.47 s (small), 2.74 s (medium) and
  5.57 s (jackpot) [observed].
- **Earnings and bans** (`Update`, 1304–1324): count the inventory change once
  via `fnv_game::casino::settle_round`. A newly earned reward or ban closes the
  menu after the whole celebration and camera return; ignore input until then.
  Revisiting a previous level does not close it. No chips left also ends play.
- The "Slots Games Played" statistic counts the spins [documented: the statistic's name,
  misc-stats.md; hypothesis: one a spin, as roulette's].
- **Leaving** (Exit) is not offered while the reels turn [hypothesis, as roulette's].

## 5. The menu (`menus\slot_machine_menu.xml`)

- The information box: 400 × 175, 10 in from the main rectangle's left and bottom, the
  bracket of lines, three rows in font 7 at 20 in, at 35, 80 and 125 down: the current
  bet, the chips, the casino's earnings [documented: `SMM_InfoRect`, its three
  displays]. The titles are set in code: NVForever's own words, "Your bet:", "Your
  chips:", "Won at <casino>:", as roulette's [design, #4495].
- Six buttons right-aligned 50 in from the right, under each other: Spin (W), Increase
  Bet (E), Decrease Bet (Q), Payout List (F), Bet Max (S), Exit (R) [documented: the
  order, `_PCButton_*`; the names from the hotrects; hypothesis: the words, set in code].
  The file puts them 144 above the box; NVForever stands them where roulette's are
  (roulette.md §5) [hypothesis].
- Dimmed: all six while the reels turn; Increase and Decrease at the limits; Spin with
  no chips [design].
- The status text (`SMM_StatusText`, font 7, right-aligned at the buttons' x, 10 down)
  [documented]: the result of a spin ("Three oranges: you win 500 chips." / "You lose 5
  chips.") or a refusal [hypothesis: the words are NVForever's].
- Payout List (F) shows the payout table of §3 in place of the reels, as the model's payout
  screen sets it out (the symbols, "= BET x" and the number); F again or Spin hides it
  [hypothesis: the model's `Payout_In`/`Payout_Out` sequences bring the screen in and
  out].
- The help message `HelpSlots` (0x00172096, Message Box, Auto Display) comes up the first
  time the menu opens, as roulette's [observed: the flags; hypothesis: once per game].
- Keys besides the file's: Esc and Tab leave, Enter spins [design].
- Sounds [observed: SOUN records named for them; design: which event each is for]:
  `GAMESlotsActivate` 0x0014D3EB as the menu opens, `GAMESlotsPullLever` 0x001489D3 at a
  spin, `GAMESlotsIncreaseBet01`–`03` 0x001489D4–D6 (in turn) and `…DecreaseBet`
  0x001489D7 as the bet changes, `GAMESlotsWinSmall` 0x001489D8 (one cherry),
  `…WinMed` 0x001489D9 (two cherries), `…WinJackpot` 0x001489DA (all triples;
  `Update`, 1280–1293), `GAMESlotsLose`
  0x001489FA when the line pays nothing.

## 6. On the screen

- **The reels on the machine itself** (nvforever `slots_view.rs`): the
  machine the player activated (the reference whose script asked; the test aid's request
  takes the nearest slot machine) turns its reels where it stands in the world, and the
  menu shows its text and buttons over the world, without the flat reels.
  - The placed models `clutter\casino\Slot_Machine01.nif`, `…01TOPS.NIF` and
    `…01Gomorrah.NIF` have three reel nodes `Reel01`–`Reel03`, all at (-0.33, 2.12, 33.69)
    in the body node and turned about X only, each holding one drum shape (`Reel0n:5`, 8
    sides, radius 8.19, 3.79 wide, centred at x -5.6, 0, +5.6 of the reel node), mapped onto
    a small strip of the cabinet's 512 × 512 `Slot_Machine01_D.dds` [observed: fnvtool nif
    decode]. The window frame in front of them faces (0, -0.97, 0.25), 15° above the
    machine's front (-Y) [observed: the frame's vertices and normals]; the handle is the
    node `Handle` at x 17, turning about X [observed].
  - The original's reel model `terminals\nv_slotmachine\nv_slotmachine-reel01.nif` (02, 03
    alike) is a drum about the axis of its node `Cylinder06`, radius about 7.25, 3.79 wide:
    its 14 shapes `Cylinder06:0`…`:13` each hold two opposite faces of one picture, so
    28 faces of equal height (360°/28) lie round it, symbol and separator in turn, each
    face the whole picture (u 0 to 1 across, v one whole turn of the picture per face).
    The shapes' material is a lighting shader with the picture and the normal map
    `textures\shared\shadefade01LOD_n.dds` [observed: fnvtool nif decode].
  - NVForever hides the drum shapes while the machine is in use and turns a drum of its own
    in each one's place, of the shape's own size (the machine's window), laid out as the
    reel model: the casino's 14 stops are the 14 symbol faces, each the symbol's picture
    (CSNO ICON, 256 × 128), a separator face between each two; each face wears a copy of
    the reel model's material, the symbol faces with their ICON pictures.
    Separators can land on the payline like any picture. Without the reel model,
    NVForever's own proportions and a copy of the drum
    shape's material without its maps. The payline is the stop facing the window (15° above
    -Y), marked by a thin red line and red arrows [design].
  - `Slot_Machine02.nif` (vWranglerSlot02) is one static shape of the same cabinet, its
    window frame where 01's is [observed]: the drums stand at 01's reel places. A machine
    model of another size gets no drums and the menu draws its flat reels (below).
  - The arm turns as the minigame model's `Forward`: 0.774 rad by 0.33 s, 0.861 by 0.5 s,
    held to 0.83 s [observed: NV_SlotMachine-Minigame.NIF], then back over 0.5 s
    [design]. The placed models have no `Forward`, coin or `Payout_*` sequences, only
    `Idle` and a still `Backward`/`Off` pose [observed], so the coins and the payout screen
    of the minigame model are not shown; the Payout List stays the menu's own.
  - The camera [design, revised 2026-11-11]: a 1.6 s pan from the
    player's view in close on the reels, where it stays for the pull, the turn and the
    stop; only a win zooms out (1.2 s) to third person for the celebration (0.8 s at 2x
    the bet up to 3 s from about 90 x, `fnv_game::slots::celebration`), then back in (1.4 s). A
    loss leaves it on the reels. Every move eases in and out (smootherstep). While the
    camera is nearer the reels than halfway to third person the player's body is out of
    its view (it came between the camera and the reels) [design].
- **The flat reels** (the fallback): three reels side by side, each a window three symbols
  high on a pale ground with the payline across the middle, the symbols the record's
  pictures (§2); while a reel turns its symbols run down through the window, slowing to
  the stop [design].
- Not built: the minigame model's coins and payout screen (nothing to play them on, above),
  the challenge `ChallengeSlotsSCRIPT`, the Atomic Wrangler's jackpot message
  `AtomicWranglerSlotsMsg` (its trigger is not read).

## 6a. At the machine in the world

- **Every machine, seated or standing** [observed: `fnvtool world refs` over every cell
  and worldspace of a 51-plugin load order]:
  207 activators whose script calls `ShowSlotMachineMenuParams`, all in interiors, in 9
  cells, 94 of them in the base game's FalloutNV.esm. The machines carry
  no furniture marker; 105 have a FURN (a stool) 43 to 110 units straight out from the
  machine's front (local -y), about 0 to the side; the other 102 have none.
  [hypothesis: the original seats the player on that stool; nothing in the data says the
  player sits to play.] NVForever seats the player on it, else stands them 44 units out
  in front facing the machine [design].
- **The idles** [observed: IDLE records]: `NVSlotMachine` is a group with no
  file under the no-lean stool tree; `NVSlotMachineInsertCoin` (`SpecialIdle_NVinsertCoin.kf`,
  5.33 s) and `NVSlotMachineLoose` (`SpecialIdle_NVLoose.kf`, 3.33 s) are under it. Their
  conditions (functions 72, 163, 77) are not decoded; NVForever plays InsertCoin as a spin
  starts and Loose on a losing spin [design], on the upper body only, over the stool's
  own loop or the standing idle.
- **A win** plays a cheer (`LooseCheeringBothArmsUp`) on the upper body for 0.8 s (2 x) to 3 s (100 x), on a
  log scale [design: up to 3 s, small wins short].
- **Leaving**: after Exit the player's view comes back at once, with no fade through
  black [observed: the four FalloutNV.esm machine scripts call only
  `ShowSlotMachineMenuParams`, no fade or image-space modifier; hypothesis: closing the
  original's menu draws no black], and a seated player gets up by the stool's getting-off
  clip 0.5 s later [design].
- The engine side: nvf-play `slots/seat.rs` (where; the spin goes out as `SlotsSpin`:
  started, result with the celebration's length, closed) and nvforever `slots_seat.rs`.

## 7. Tests

- `fnv_game::slots` unit tests: reel construction, all 13³ base draws, Luck gate,
  retries, adjustments, payout rows, cherry positions, steps and limits.
- Smoke `slots` (tools/smoke/scenarios/): a slot machine at The Tops (0x0016546A in
  `TOPSCasino`) activated with 200 chips. Three oranges net 500, a middle cherry
  with a blank nets 10, a loss costs 5, and another jackpot nets 2,500 and closes
  the menu on the first reward tier. Screenshots cover help, spinning, a result
  and the payout list.
- Smoke `slots-seated`, `slots-standing`, and the holster variants: The Tops' machine on its stool, Gomorrah's standing.
- Smoke `slots-3d` and `slots-3d-static`: the reels turning on The Tops' machine
  (its own reel nodes) and on the Atomic Wrangler's static machine, the camera's shots.
- Test aid `NVF_PLAY_TEST_SLOTS` (nvf-play `slots.rs`): `reels:0-7-2` forces
  blank/cherry/BAR, bypassing both the random draw and Luck.

## 8. Open questions for the owner

- The words of the buttons, the info rows and the status line (a screenshot of the
  slot menu, one of a win and one of the payout list would settle them).
