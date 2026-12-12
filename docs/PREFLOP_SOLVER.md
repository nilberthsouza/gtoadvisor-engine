# Preflop solver (M05, issue 19) - design

Status: design decided 2026-12-12 (owner delegated the decisions). Slices a, b and c are merged;
the `solve` operation of the CLI (docs/API_CONTRACT.md) runs them.

## Decisions and where each risk is tracked
| Id | Decision | Risk | Issue |
|---|---|---|---|
| D1 | Flop leaves use equity realisation, `R = 1.0` per player by default, declared in every result as `leaf_model` | read as GTO; replaced when postflop exists | 53 |
| D2 | `R` configurable per player; defaults symmetric | too loose out of position | 54 |
| D3 | Heads-up, no rake in the first slice; rake rejected | general-sum game | 55 |
| D4 | 2 players only; 3+ rejected | no equilibrium guarantee | 56 |
| D5 | 169-class equity matrix by seeded Monte Carlo, per-pair RNG streams | noise, cost, bias | 57 |
| D6 | Class strategies are not postflop ranges as they are | suits matter after the flop | 58 |
| D7 | Vectorised CFR, single thread, deterministic order | memory, speed, thread count | 59 |

## Scope
Heads-up preflop only (two players), on the M04 `GameTree`. Both players hold a range; the
solver finds a strategy per hand and per decision node. Multiway and rake are out of scope here
(see Limits).

## Why the generic `cfr::Solver` is not used
`cfr::Solver` walks one deal at a time. Preflop has 1326 x 1225 / 2 (about 812,000) deals, so a tree of about 50
nodes would cost millions of node visits per iteration, each building strings. The preflop
solver instead keeps one vector per tree node (one entry per hand) and updates all hands in a
single pass ("vectorised CFR"). It reuses `cfr::regret_matching`, `cfr::Variant` and the
exploitability definition; the generic crate stays the oracle (a two-hand toy range must give
the same answer in both).

## Hand abstraction
169 hand classes (`cards::HandClass`), which is lossless preflop except for card removal. Card
removal is kept exactly: for classes `i` and `j`, `n_ij` is the number of non-conflicting combo
pairs, and the chance probability of the deal is proportional to `w_i * w_j * n_ij` (weights from
the ranges, combos counted as in `ranges`). Equity of `i` against `j` is the average over those
combo pairs.

## Leaves
| Leaf | Value for player p (chips) |
|---|---|
| Fold | exact: `TerminalNode::fold_payoffs` |
| AllInShowdown | `pot * eq_ij - contribution_p` (board runs out, no further betting) |
| Flop | **(D1)** needs a postflop value; see below |

Equity matrix `eq_ij`: Monte Carlo with a seeded stream (`EngineRng::stream(seed, "preflop-equity")`),
a fixed sample count per class pair, computed once per job. The sample count and the standard
error are recorded in the result. Exact enumeration of 169 x 169 pairs is out of reach.

### Value of a Flop leaf (D1, D2)
Postflop play does not exist until M06-M07. Proposal: **equity realisation**. The player is paid
`pot * eq_ij * R_p - contribution_p`, with `R_p` a declared factor (default 1.0 = the hand is
checked down). This is a modelling assumption, not a solution of the postflop game, so:
- every result carries `leaf_model: "equity_realisation"` and the factor(s) used;
- results are labelled "preflop strategy under an equity-realisation assumption", never GTO;
- `R_p` differs by position in real play (in position realises more), so the request allows one
  factor per player; the default of 1.0 for both is symmetric and zero-sum.

Rejected alternative: refuse trees with Flop leaves until M06 (safer, much less useful).

## Algorithm
Vectorised CFR+ (decision recorded after benchmarks on Leduc and the first preflop runs, see
BENCHMARKS.md). Per iteration and per updated player: forward pass computing reach vectors,
backward pass computing counterfactual values, regret update, strategy sum. Deterministic: fixed
traversal order, no randomness after the equity matrix, single thread until M08.

## Exploitability
Exact best response on the same tree and vectors; reported in chips, bb and % of pot at the root.
A result is `converged` only if it meets the requested target.

## Limits and warnings
- Rake (M04 `RakeConfig`) makes the game general-sum: CFR has no guarantee. First slice rejects
  `rake > 0` with `UNSUPPORTED_CONFIGURATION`; a later slice solves it and emits a warning.
- 3+ players: no equilibrium guarantee, rejected for now.
- Checkpoint and cancellation hooks: the iteration loop takes a callback between iterations
  (completed in M09).

## Tests (to write first)
1. Class matchup counts: sum of `n_ij` equals 1326 x 1225 = 1,624,350 over ordered pairs (each combo leaves C(50,2) = 1225 disjoint ones); symmetric.
2. Equity matrix: `eq_ij + eq_ji` is 1 within the Monte Carlo error; AA vs KK about 0.82.
3. Shove-fold toy tree (jam or fold, 10 bb): known Nash push ranges within a tolerance; and a
   two-class range must match `cfr::Solver` on an equivalent hand-built `Game`.
4. Zero-sum check: payoffs of both players sum to zero at every leaf (no rake).
5. Exploitability falls with iterations and is reported in chips, bb and % of pot.
6. Determinism: same seed and config give identical strategies.
7. Rake > 0 and 3 players are rejected with a clear error.

## Slices
a. `class-matchups` and the equity matrix (tests 1-2).
b. Vectorised solver on a tree with Fold and AllInShowdown leaves (tests 3-6).
c. Flop leaves with equity realisation (D1, D2).
d. Rake with warning.
