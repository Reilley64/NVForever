# Caravan (the card game)

The original's Caravan card game: a dialogue line runs `ShowCaravanMenu` and the player
bets caps against the speaker, builds a deck of at least 30 cards from the cards they own
and plays three caravans against the speaker's three. Rules and the opponent:
`fnv_game::caravan`; the menu: nvf-play `caravan.rs` (drawn flat in `caravan/screen.rs`
from the game's textures).

Sources: FalloutNV.esm (the CCRD and CDCK records, the dialogue result scripts, the card
and deck items' scripts, the four `HelpCaravan*` messages), the menu files
`menus\caravan_*.xml` and their prefabs (`Fallout - Misc.bsa`), the textures and models
under `terminals\nv_caravan\` and `terminals\nv_playingcards\`, the sounds under
`sound\fx\fx\games\caravan\`, the GECK wiki (owner's export: ShowCaravanMenu,
AddCardToPlayer, GetMenuTargetRef), the Fallout fandom wiki's Caravan page (pasted by the
owner, 2026-10-19), 43 screenshots of a game against Ringo taken by the owner
(2026-10-19, kept privately in `C:\fnv-private\caravan`) and the owner's rulings of
2026-10-19. Additional behavioral references below name functions and lines in
`fnv_decomp` (2b07cb3e); unqualified line numbers refer to
`src/fallout/interface/menus/caravanmenu.cpp`.

## 1. Opening it

- `ShowCaravanMenu deck difficulty maxBetPercent` (0x125A) starts a game against the
  calling reference with the deck form (CDCK) as the opponent's cards, a difficulty from
  0 to 3 and the share of the opponent's currency the opponent bets at most [documented:
  GECK wiki ShowCaravanMenu]. Every shipped call is in a dialogue line's end result,
  bare (on the speaker), with difficulty 0 or 1 and shares from 0.25 to 1 [observed: 29
  calls in the decompiled INFO results, e.g. Ringo `CaravanDeckRingo 0 0.25`, Johnson Nash
  `CaravanDeckNash 1 0.25`].
- The NPC plays at the supplied difficulty (§6), not a level inferred from its deck
  [observed: `CaravanMenu_Create` 4682–4685].
- The menu's code to scripts is 1083 [documented: GECK wiki GetMenuTargetRef, "1083 The
  opponent actor in a Caravan game"]. It is a menu: the world and the game clock stand
  still (`PlayState::Menu`).
- The game limits some players set (five games) are kept by their dialogue scripts, not by
  the menu [observed: `set 0x00157F76.inashcaravangames to … + 1` beside the call].
- Refused, with a corner message, when the player owns fewer than 30 cards [hypothesis:
  the words and the refusal are NVForever's].

## 2. Cards and decks

- A caravan card is a CCRD record: name, model, `TX00` face and `TX01` back textures
  (`textures\terminals\NV_PlayingCards\Deck<x>\card<x>_<code>.dds`), then two INTV, suit
  then value (suit 1 Hearts, 2 Spades, 3 Diamonds, 4 Clubs, 5 Joker; value 1 Ace, 2–10, 12
  Jack, 13 Queen, 14 King, 15 Joker) [documented: xEdit, simulation.md §1; observed:
  `CardClubs10b` INTV 4 then 10]. FalloutNV.esm holds 270 cards in several sets (the
  Tops, Gomorrah, the Ultra-Luxe, the Lucky 38, decks B, G, L, T, U) [observed].
- A deck is a CDCK record: `EDID`, `FULL` and one `CARD` subrecord per card, a card's
  FormID (u32) [observed: `CaravanDeckNash` "Mojave Express Spectacular", every CARD 4
  bytes naming a CCRD]. FalloutNV.esm holds 13 [observed].
- The player's cards are not kept as items. Every card's script, when the card is added
  to the player's inventory or the player activates it in the world, runs
  `AddCardToPlayer` and takes the card away (`RemoveMe`, or `Disable` + `MarkForDelete`)
  [observed: SCPT 0x0015D7B0]. `AddCardToPlayer` "adds a playing card to the player's
  Caravan deck" [documented: GECK wiki]. NVForever keeps the player's cards as a list of
  card forms (`PlayerState::caravan.cards`), saved with the game.
- Ringo's Caravan Deck item (MISC `CaravanDeck`) moves every item of container 0x0015D8B1
  to the player the first time it is added [observed: `CaravanDeckScript`], so each of
  those cards goes through the card script above. RemoveAllItems therefore runs OnAdd
  on what it moves into a container (once per stack, as AddItem once per call)
  [hypothesis: the GECK wiki's OnAdd runs when the object is added to a container; until
  2026-10-23 NVForever ran none and the player owned 0 cards after Ringo's gift, owner's
  playtest list 7 item 8].

### 2.1 The card's shape (2026-11-12)

- The card pictures are opaque, corners included. The faces and backs are DXT1, 128 by
  256, with no transparent texel; their corners are pale paper [observed: cardb_s09.dds,
  cardg_back.dds, cardt_c01.dds, the first level's corner blocks].
- The original's card models round the corners with their shape. The face of
  `meshes\terminals\nv_caravan\player_1_01.nif` is a 12-point outline, 2.5 across and 3.5
  long. Each corner is cut by three points, in the top right quarter (1.107, 1.75),
  (1.205, 1.705) and (1.25, 1.597), mirrored into the others [observed: its 12-vertex
  NiTriStripsData; the 24-vertex shapes are the shadow round it].
- Its picture coordinates lay the whole picture (0 to 1 both ways, the 128 across the
  card's width) on the full 2.5 by 3.5 rectangle, so each outline point takes the
  picture at its own place: 0.0572 and 0.0437 at the corner's ends, 0.018 and 0.0129 at
  its middle point, and one minus those [observed: the same block's UVs]. No part of the
  picture is inset, and nothing lies past 0 to 1. The picture's corners outside the
  outline are near white (an `fffaff` texel at 0,0 outside the drawn grey arc) and are
  never drawn [observed: cardb_s09.dds].
- NVForever draws a Caravan or poker card as that outline fitted to the card's size, the
  picture laid on it as on the whole rectangle (`card_shape.rs`) [design]. Before
  2026-11-12 the card was a full rectangle and its square corners showed past the rounded
  ones [design]. Blackjack draws the game's own card
  models, so it already has the outline.

## 3. The bet (first screen)

From the screenshots [observed] and the in-game help `HelpCaravanBetting` [documented]:

- One bet per game. The opponent bids first: the line under its name shows the bid. The
  player's line "Current Ante" starts at 0, "Total Funds" is the player's currency.
- Buttons: "Auto Match W)", "Raise A)", "Accept F)", "Exit R)" [observed]. Accept is
  dimmed at an ante of 0; after Auto Match with fewer caps than the bid the ante is the
  player's funds and Raise is dimmed [observed: Ringo bid 54, the player held 18; Auto
  Match gave 18, and the pot on the table was 36].
- The opening bid is the opponent's currency times `maxBetPercent`, rounded down.
  Auto Match matches the current bid up to the player's funds. The NPC can match a
  raise up to the unrounded opening bid plus that bid times the player's Barter / 100,
  truncated and capped by the NPC's funds [observed: `PrepareAnteMenu` 16246–16247,
  `CaravanMenu_QuantityMenuCallback` 293–316, `CaravanMenu_DoGamepad` 18159–18171].
  Raise still increments by a tenth of the current bid (at least one) rather than
  opening a quantity picker [design]. A zero NPC bid allows a free game.
- The agreed ante is the lower offer, the displayed pot twice that. Inventory changes
  only on settlement, by one ante from loser to winner (§3.1) [observed:
  `PrepareDeckMenu` 3290, `PrepareGameMenu` 19069, `PrepareResultsMenu` 3597].

### 3.1 Other currencies (2026-10-19)

- [documented: `HelpCaravanBetting` (MESG 0x00000186): players "are allowed to use any
  common currency available", "bottle caps are common, players may also offer NCR dollars
  or Legion coins"] Each side's funds ("Total Funds" for the player, the bid's base for the
  opponent) are caps plus Caravan money (CMNY), **not** the similar MISC forms. Example:
  `MoneyNCR20` (00176AC8) counts for 8 caps; `NCRMoney20` (0013A4D7) is ordinary loot.
  [observed: FalloutNV.esm; `ComputePlayerAndTargetTotals` 3080–3120, form type 116].
- Transfer whole CMNY items in inventory order, taking only what fits in the remaining
  ante. The winner receives the remainder in caps even if the loser has too few caps
  and only larger notes; no note is broken for change [observed: `TransferBarterItems`
  8018–8111]. NVForever uses inventory FormID order, with merchant stock before carried
  funds when paying out a player win; the exact order of the original barter list is
  uncertain. NPC winnings go to the actor. Log example:
  `caravan: the player's ante 54 paid with 6 caps, 6 x $20 NCR`.

## 4. Building the deck (second screen)

- At least 30 cards [documented: `HelpCaravanDeckBuilding`; owner ruling 2026-10-19].
- Two rows of cards: the top row is the deck being built ("Caravan Deck" and its count),
  the bottom row every card owned ("Total Cards:", "All Cards"); "Add W)" moves the
  bottom row's middle card up, "Remove A)" takes the top row's middle card out,
  "Randomize Caravan Deck S)" makes a new random deck, "Play Caravan F)" starts the game
  [observed: screenshots; the rows scroll left and right under the arrows]. A card owned
  twice (the same form) is offered once [documented: fandom wiki].
- The last selection is remembered, even if the player exits the builder with fewer
  than 30 selected [observed: `CaravanMenu::Close` / `UpdateCardSelection` 622–649].
- Randomize chooses 30 through one less than the number owned, or all 30 if only 30
  are owned; selection is without replacement [observed: `CaravanMenu_DoGamepad`
  18392–18411, `GetRandomUInt` in `bscore/bsrandom.cpp` 84–92].

## 5. The game (third screen)

From the help messages `HelpCaravanStartingCaravans` and `HelpCaravanContractWar`
[documented], the fandom wiki [documented], the screenshots [observed] and the owner's
rulings:

- Each side draws 8 cards from its shuffled deck. The three tracks are named on the
  table: Boneyard, Redding, Shady Sands for the opponent, Dayglow, New Reno, The Hub for
  the player [observed: carved into the table, a value beside each name]. The opponent's
  caravans lie at the top, the player's below; hands and decks at the right with the
  number of cards left on each deck [observed].
- **Opening.** In turn, each side lays one numbered card or ace on one of its own empty
  caravans until both have three. Laying a card draws none. A discard draws one and
  **keeps the turn**. Discard Track is disabled. The opponent starts [observed:
  `CaravanMenu_DoIdle` 17179–17237, 17653–17668].
- **Contract war.** Play a card and draw if available, discard and redraw (now
  passing the turn), or discard a whole caravan. A hand discard requires a card
  left in the deck and no placement in progress, including in the opening [observed:
  `CaravanMenu_DoGamepad` 18273–18291, 18439–18455].
  Buttons: "Select Card W)", "Discard Card Q)", "Discard Track E)", "Cancel R)" (Cancel
  forfeits the game) [observed].
- **Numbered cards and aces** go on the player's own caravans only. A caravan's suit is
  its last card's, its direction (up or down) is set by its last two cards. A card must
  carry on the direction or match the suit, and never repeat the last card's value
  [documented: the help].
- Each caravan holds up to seven bases (numbers or aces), each with up to three face
  cards. No face card, even a Jack, can target a full stack [observed:
  `CaravanMenu_IsValidCardPlacement` 13094–13116].
- **Face cards** go on a numbered card or ace in any caravan:
  - Jack: that card and every face card on it leave the table.
  - Queen: reverses the caravan's direction and makes its suit the queen's. Only on a
    caravan's last card [observed: `CaravanMenu_IsValidCardPlacement` 13114–13115].
  - King: doubles the card it is on, and each further King doubles it again (10 → 20 →
    40) [owner ruling 2026-10-19].
  - Joker on an ace: every other numbered card or ace of the ace's suit leaves the table
    (with their face cards); on 2–10: every other card of that value leaves. Several
    Jokers may go on one card [documented]. NVForever retains survivors in order;
    it does not emulate a possible stale last slot on a full track [uncertain:
    `CaravanMenu_DoIdle` 17493–17535].
- **Value and sale.** A caravan's value is the sum of its numbered cards (aces 1, Kings
  doubling). A caravan is sold at 21 to 26 when it is higher than the opponent's on the
  same track, or the opponent's is not in range; tied values sell neither [documented].
  A value over 26 is shown in red [observed: "36"]; a value in the sold range, 21 to 26,
  in white [observed: buckallobill, in game, FNV 1.4.0.525]. The menu file sets no colour for the values
  (`caravan_game_menu.xml`, `CGM_*TrackNValue`) [observed]: the game's code does.
- **The end.** The game ends when all three tracks are sold; the side with two or three
  wins the pot. If sales do not settle it, either side with no hand **and** no deck
  loses before the next move [observed: `CheckCaravanResult` 14277–14327,
  `CaravanMenu_DoIdle` 17627–17652]. Cancel forfeits (a loss).
- Top right: "Ante Pot:", "Net Total:" and "Win/Loss:" show this game's pot and
  lifetime NPC results [observed: `PrepareGameMenu` 19066–19074].

## 6. The opponent

- `vanilla_ai::choose` uses the requested difficulty. Opening preferences depend on
  the hand; during contract war, building, repair and attack priorities compete
  before fallback discards [observed: `CaravanMenu_ProcessAI` in
  `src/staging/blk_00740000_od.cpp` 1494–2498]. Equal priority uses scan order
  [hypothesis]; no Luck bonus or random score noise. If the NPC has no legal
  move (for example, only faces and no draw pile in the opening), it forfeits
  rather than hanging the menu [design].
- It takes a moment over each move (0.8 to 1.4 s) [design].
- The previous position-scoring heuristic remains for the test aid's player and
  explicit Better Caravan AI options (§9). Only the latter derive NPC skill from
  deck face-card share (10% or less → 0, 35% or more → 1) [design].

## 7. Results (last screen)

"Press Any Button to Continue", "Winnings to Date:", "Losses to Date:", "Win/Loss
Totals:", "Biggest Ante Pot Won:" over the betting table [observed]. The results
are lifetime totals. Each game contributes a single ante to winnings or losses,
and the largest win is also a single ante, not the doubled pot [observed:
`PrepareResultsMenu` 3514–3577]. Existing per-opponent records remain in saves;
`CaravanState::totals` combines them without a migration.

Each NPC result counts Caravan Games Won (37) or Lost (38) once, via the existing
`count_stat` → `challenge_stat` path. These are the misc stats named by the Caravan
challenges [observed: FalloutNV.esm CHAL 00165777, 00165778, 0016BA4E; type 11].

## 8. Not built

- The original's own 3D table layout. Its models are in `meshes\terminals\nv_caravan\`:
  the table, one model per caravan place of each side (`player_<track>_<n>`,
  `opponent_<track>_<n>`, seven places a track) holding four cards each (the card and up to
  three face cards over it, each a quarter card to the right), the decks and the hands; they
  have no animation sequences, and where the original puts them at run time is not known
  (the player's places lie off the table model) [observed: the files' nodes]. NVForever's
  game screen is drawn in 3D its own way instead (nvforever `caravan_view.rs`) [design]:
  the planks (`nv_caravan-table01.dds` and its normal map) and the cards' own textures as
  lit, shadowed cards, seen straight down where the flat screen puts them, so the screen's
  names, values, outlines and buttons lie over them; a warm lamp above the table's left.
  Moves slide: a card played goes from the hand to its place (the opponent's turns face up
  on the way), a card drawn comes from the deck, a card thrown away leaves off the left.
  The bet, deck building and results screens stay flat.
- The help messages are shown once each, over the screen they explain (betting, deck
  building, the opening, the contract war) [hypothesis: the original's tutorial timing
  is unknown].
- On the betting screen the help box (the tutorial box, 0.8 of the view) is made smaller
  about its middle so its lines end 40 units above the bet box and left of the buttons'
  labels, in the table frame's units, scaled into the view (`help_clear`,
  `lockpick::help::box_rect`); at full size it ran through both (issue #1663) [design: the
  original's placement over this menu is not captured].

## 9. Better Caravan INI compatibility

Clean-room support for `BetterCaravan.ini` (`crates/fnv-game/src/caravan.rs`,
`engine/nvf-play/src/caravan.rs`, `engine/nvf-play/src/caravan/screen.rs`).

**Sources and provenance.** All 16 key names, `[Better Caravan]` section name, install
path (`Data\NVSE\Plugins\BetterCaravan.ini`), and key meanings come strictly from
**Better Caravan v1.9** (by lStewieAl), Nexus Mods
`https://www.nexusmods.com/newvegas/mods/81002`, specifically the public Nexus mod page
and the shipped `Data\NVSE\Plugins\BetterCaravan.ini` file with its inline `;` comments
[documented: Better Caravan v1.9, `https://www.nexusmods.com/newvegas/mods/81002`,
shipped `Data\NVSE\Plugins\BetterCaravan.ini`]. The third-party plugin's DLL/binary and
source code were never consulted.

- **Lookup and vanilla-unchanged default:** when opening the Caravan menu,
  `BetterCaravanConfig::load_from_game` reads `Data\NVSE\Plugins\BetterCaravan.ini`
  first [documented: Better Caravan v1.9 archive install path
  `Data\NVSE\Plugins\BetterCaravan.ini`] and falls back to
  `Data\Config\BetterCaravan.ini` [design: NVForever fallback lookup path, not stated in
  Better Caravan v1.9's shipped package or Nexus page] through `ModFiles` and the Data
  VFS. When neither file exists, every option defaults to off (`false` / `0` / `None`),
  leaving unmodded vanilla Caravan rules, visuals, key bindings, RNG draws, and AI
  bit-for-bit unchanged [design].
- **INI syntax** [design]: UTF-8 BOM safe (both UTF-8 `\u{FEFF}` and Latin-1-decoded
  `0xEF 0xBB 0xBF` bytes from `ModFiles`), ASCII case-insensitive section (`[Better Caravan]`)
  and key matching, `;` and `#` comment lines skipped, inline comments stripped on boolean,
  integer, and key-name values, and full trimmed text preserved (including `=` characters)
  for `sDescription*` strings.
- **AI options** (`bAiFixes`, `bImprovedAI`) [documented: key names and comments in
  Better Caravan v1.9 shipped `Data\NVSE\Plugins\BetterCaravan.ini` ("; fix various
  oversights in the AI", "; make various changes to improve NPC win detection");
  **design: `bAiFixes` and `bImprovedAI` are NVForever's own scoring heuristics on top of
  `evaluate`/`choose`, NOT Better Caravan's AI implementation**]:
  - When both are off, the NPC uses `vanilla_ai::choose`, even with visual options on.
  - `bAiFixes` [design: NVForever heuristic]: deterministically prefers immediate wins
    and avoids immediate losses without noise/attack penalties overriding them; rewards
    busting an opponent caravan over 26 and penalizes sabotaging one's own winning
    caravan, discarding a non-busted track, or playing a face card that helps/un-busts
    an opponent's caravan.
  - `bImprovedAI` [design: NVForever heuristic]: adds table-state win-threat detection
    (heavily rewards breaking an opponent's 2-track lead, penalizes leaving the opponent
    at 2 winning tracks, rewards securing a 2nd winning track and stronger 21–26 totals,
    and lowers low-skill noise and attack hesitation).
- **Move preview and winning highlight** (`bPreviewMoveResult`,
  `bHighlightWinningCaravans`) [documented: Better Caravan v1.9 shipped
  `Data\NVSE\Plugins\BetterCaravan.ini` comments ("; show the resulting caravan values
  when hovering over a move", "; highlight winning caravans in white"); design: NVForever
  display formatting]:
  - `bHighlightWinningCaravans`: renders any caravan currently winning its track (21–26
    and ahead of the opponent) in white (`Color::WHITE`) instead of amber.
  - `bPreviewMoveResult`: previews the resulting values and track winners of all six
    caravans for the highlighted placement or track discard (`Game::preview_move`) as
    `old->new` ASCII text (red if busting over 26, white if winning with
    `bHighlightWinningCaravans`, warm highlight otherwise), updating both on keyboard
    navigation and on pointer hover over a placement mark.
- **Deck modification at match start** (`iModCardMode`, `iModCardCount`) [documented:
  Better Caravan v1.9 shipped `Data\NVSE\Plugins\BetterCaravan.ini` comments ("; randomly
  modifies your deck when starting the minigame", `0 = add`, `1 = remove`, `2 = replace`,
  "; number of cards to randomly modidy"); design: match-only deck mutation and
  `MIN_DECK` floor]:
  - Active only when `iModCardCount > 0`; leaves the saved deck untouched and modifies
    only the dealt match deck (`apply_deck_mod`). `Add` adds up to `count` unused owned
    cards, `Remove` removes up to `count` cards while keeping at least `MIN_DECK` (30)
    cards when the deck starts at or above `MIN_DECK`, and `Replace` swaps up to `count`
    deck cards with unused owned cards.
- **Opponent cards face up** (`bViewNpcCards`) [documented: Better Caravan v1.9 shipped
  `Data\NVSE\Plugins\BetterCaravan.ini` comment ("; deal opponent cards face up (cheat)")]:
  draws cards in the opponent's hand face up when non-zero; face down otherwise.
- **Face-card reminders** (`sDescriptionJack`, `sDescriptionQueen`, `sDescriptionKing`,
  `sDescriptionJoker`) [documented: Better Caravan v1.9 shipped
  `Data\NVSE\Plugins\BetterCaravan.ini` comments ("; reminder shown when viewing a
  Jack/Queen/King/Joker"); design: banner placement]: displays the configured reminder
  text while viewing a matching face card in the Deck builder or Play hand
  (`active_face_description`).
- **Additional directional keys** (`sKeyUp`, `sKeyDown`, `sKeyLeft`, `sKeyRight`)
  [documented: Better Caravan v1.9 shipped `Data\NVSE\Plugins\BetterCaravan.ini` comments
  ("; additional key for the up/down/left/right input"); design: key mapping and vertical
  track stepping]: parsed case-insensitively (`parse_better_caravan_key`) and
  deduplicated against all vanilla keys bound in that stage (so overlapping configs such
  as WASD never fire conflicting actions). In `Deck`, Left/Right scroll cards and Up/Down
  map to Add/Remove. In `Play`, Left/Right step horizontally across hand cards or
  destinations, Up lifts a hand card onto the table or moves upward along a track (player
  cards to opponent cards), and Down moves downward along a track or returns to the hand
  from the bottom (`step_vertical`).
- **Debug logging** (`bDebug`) [documented: Better Caravan v1.9 shipped
  `Data\NVSE\Plugins\BetterCaravan.ini` comment ("; print various debug statements to
  help test the minigame"); design: log lines]: emits `caravan [BetterCaravan debug]: …`
  `info!` lines for loaded config path/flags, deck modification, and AI move choices;
  silent when off.
