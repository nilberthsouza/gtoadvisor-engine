# Betting model and preflop tree (M04)

Implemented in `betting-model` and `game-tree`, on top of `poker-core`.

- `poker-core` decides what is **legal** (min bet, min raise, all-in, chip conservation).
- `betting-model` decides which legal actions the **model offers** (sizes, caps, all-in rules,
  open limping) and computes rake. Nothing about a betting structure is hardcoded.
- `game-tree` builds every action sequence the configuration allows and records the chip
  accounting at the leaves. It carries no strategy and no cards.

## BettingConfig

| Field | Meaning |
|---|---|
| `sizes` | Size options by aggression depth. Entry 0 applies when nothing has been bet or raised on the street (an open, or a bet), entry 1 when facing one (a 3-bet, a raise), and so on; the last entry covers every deeper level. Posted blinds are not aggressions. |
| `max_aggressions` | No bets or raises once this many have been made on the street (at least 1). |
| `always_all_in` | Offer all-in as an extra option whenever raising is possible. |
| `all_in_stack_fraction` | A bet or raise using at least this fraction of the player's chips on the street becomes all-in (no tiny leftover stacks). `None` disables it. |
| `allow_open_limp` | Preflop: may a player facing only the blinds call? When false they must fold or raise. The big blind's check option is unaffected. |

A size is a `SizeSpec`; every one produces a "raise to" total for the street:

| Spec | Raise to | Example |
|---|---|---|
| `PotFraction(f)` | `current_bet + f * (pot + to_call)` (a bet of `f * pot` when nothing has been bet) | `0.75` on a 6 bb pot bets 4.5 bb |
| `Multiple(m)` | `m * current_bet` (`m * big blind` if nothing has been bet) | `2.5` preflop opens to 2.5 bb; `3.0` facing a 2.5 bb open is a 3-bet to 7.5 bb |
| `Absolute(chips)` | that total | |
| `AllIn` | all the player's chips | |

Rules applied after computing a size: below the minimum raise it is raised to the minimum; above
the player's chips it becomes all-in; the stack-fraction rule may turn it into all-in; equal
results merge into one action. Output order is fixed: fold, check, call, then bets or raises by
increasing size. A player who cannot cover the current bet may only fold or call. Every action
offered is accepted by `BettingState::apply` (fuzz-tested).

## Rake

`RakeConfig { percent, cap, no_flop_no_drop }`: rake is `floor(pot * percent / 100)`, limited by
`cap` (`None` = uncapped, `Some(0)` = no rake). With `no_flop_no_drop` a hand that ends before the
flop pays nothing; an all-in preflop still sees a board and pays. The contract's `rake` object
has only `percent` and `cap`, so the flag must be stated explicitly by the caller until the
contract carries it (tracked in the issues).

## Preflop tree

`build_preflop_tree(&PreflopConfig)` takes stacks (in preflop acting order), blinds, ante, the
`BettingConfig`, the `RakeConfig` and a `max_nodes` limit. Nothing is defaulted. It supports 2 to 9
players; heads-up is the design target and larger tables hit the node limit quickly.

Leaves (`TerminalKind`):

| Leaf | Meaning |
|---|---|
| `Fold { winner }` | everyone else folded; payoff is fixed (`fold_payoffs`: winner gets pot minus rake, everyone loses their contribution) |
| `AllInShowdown` | two or more players in, at most one with chips left to bet: the board runs out |
| `Flop` | betting closed with two or more players who can still bet: a postflop subtree continues (M06) |

Each leaf stores the pot, the rake, each player's contribution (antes included) and who is still
in. `GameTree::check()` verifies the structure (actions lead to existing nodes, every node is
reached once) and that contributions add up to the pot. `find(&path)` returns the node a list of
actions reaches, which the app's trainer needs to address nodes by path.

Node ids follow depth-first order with actions in the order `legal_actions` returns, so building
the same configuration twice gives equal trees.

## Validation evidence

| Check | Result |
|---|---|
| Heads-up jam-or-fold with 2 bb stacks, counted by hand | 5 nodes (2 decisions, 3 leaves); with limping 10 nodes (4 and 6) |
| Three-handed jam-or-fold, counted by hand | 13 nodes (6 decisions, 7 leaves) |
| Sizes by depth, heads-up 100 bb (2.5x open, 3x, 2.2x, cap of 4 raises) | 2500, 7500, 16,500, 36,300, then fold/call only |
| Pot-fraction raise postflop (6 bb pot, bet 3 bb) | raise to 15 bb (3 + 12) |
| Replay of every root-to-leaf path through `BettingState` | actions, pots and contributions match the tree (3 configurations, including antes and unequal stacks) |
| Fuzz: 1500 random configurations and hands | every offered action accepted by `apply` |
| Fold payoffs | sum to minus the rake |

Test results from the owner's runs are recorded in `feature-log/FEATURES.md`.

## Reopened betting

A raise smaller than the last full raise (only possible all-in) does not change the minimum raise.
A player who has already acted on the street may raise again only if the bet has grown by at
least a full raise since their last action, counting short all-ins together (`BettingState::can_raise`).
Otherwise they may call or fold, and `legal_actions` offers no raise. Players who have not yet
acted can always raise. A check counts as having acted, so a short all-in bet below the minimum
does not let a player who checked raise. Rule sets differ on that last case; this follows the
common tournament rule.

## Postflop tree (M06)

`build_postflop_tree(&PostflopConfig)` builds a heads-up spot from the flop, turn or river. Nothing
is defaulted: street, board, pot, big blind, the two seats (`oop` acts first, `ip` last), the
previous aggressor, one `StreetBetting` per street up to the river, rake and `max_nodes`.
`StreetBetting` holds a `BettingConfig` per player and `allow_donk`, so sizes and raise caps differ
by street, player and aggression depth. `max_aggressions` is the acting player's own cap.

A donk bet is OOP betting first on a street when IP made the last bet or raise of the previous
street (`previous_aggressor` for the first street). After a checked-through street nobody holds the
initiative, so OOP may bet.

| Node | Meaning |
|---|---|
| `Decision` | a player acts; `edges` list each offered action |
| `Chance` | the turn or river is dealt; one child stands for every card |
| `Terminal` | `Fold { winner }` or `Showdown` |

The betting does not depend on the card dealt, so the run-out is part of the path, not of the
tree: `find(&[Step::Action(..), Step::Deal(card), ..])` addresses a spot and refuses cards already
on the board. A solver still needs separate strategies per run-out. A called all-in before the
river is a `Showdown` leaf with no further chance nodes.

A leaf stores the street, the pot (starting pot plus both contributions), the rake and each
contribution since the spot began. An uncalled bet is returned first, also on a fold, so it is not
raked. `payoffs(winner)` gives net chips relative to the start of the spot: the winner gets the pot
less rake, a tie halves it, everyone loses their own contribution. The starting pot is there to be
won, so the two payoffs add up to the starting pot less rake.

## Size rules per street

`StreetBetting` adds two rules applied after the donk rule:

- `all_in_below_spr`: when the player's stack is at most this many pots and a bet or raise is
  offered, all-in is offered too.
- `merge_tolerance`: going from the largest size down, a size within this fraction of the next
  larger one is dropped, so all-in survives.

## Board, run-outs and ranges

- `cards::texture` classifies the flop suits (rainbow, two-tone, monotone) and whether the board
  is paired.
- `Isomorphism` finds the suit renamings that leave both ranges, the flop (as a set) and every
  later card unchanged. `deals(board, coverage)` lists the turn or river cards with the number of
  cards each stands for. `Coverage::Sampled` draws a seeded subset and reports how many cards it
  covers.
- `SpotRanges` holds OOP and IP weights with the board removed, updates them as cards come and
  gives the weight of compatible hand pairs. A range with no combo left is refused.
- `Range::from_class_weights` turns a preflop strategy into a starting range.
- `showdown_winner` compares two hands with `hand-evaluator`.

## Size estimate

`estimate::estimate(&tree, &ranges)` counts boards per street, information sets and the bytes of
two `f32` per action, hand and board, only for hands that fit the board: what the solver
allocates. `estimate_with` takes the storage (16-bit) and card buckets; with buckets it is an
upper bound. `bytes_without_isomorphism` is a rougher upper bound. `check_budget` refuses with
`INSUFFICIENT_MEMORY`.

## Presets (version 1)

| Name | Meaning |
|---|---|
| `srp/v1`, `3bet/v1`, `4bet/v1` | button against big blind, raises to 2.5, 8 or 22 bb, small blind folded |
| `sizing/small/v1` | bet 33%, raise 2.5x |
| `sizing/standard/v1` | bet 33% or 75%, raise 3x |
| `sizing/large/v1` | bet 75% or 125%, raise 3.5x |
| `sizing/geometric/v1` | one pot fraction per street that is all-in on the river |

All profiles use at most 3 raises per street, all-in from 67% of the stack and a 10% merge
tolerance. Stack depths offered: 40, 100 and 200 bb. A preset only expands into explicit values.

## Known limits

- The postflop tree is heads-up only; solving it is described in `POSTFLOP_SOLVER.md`.
- The preflop tree ends at the flop; leaf values against ranges come with the solver (M05).
- Multiway trees grow quickly; use `max_nodes` and fewer sizes.
