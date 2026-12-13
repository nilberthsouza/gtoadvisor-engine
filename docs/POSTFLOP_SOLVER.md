# Postflop solver (M07)

Crate `postflop-solver`: heads-up flop, turn and river spots on the tree of `BETTING_MODEL.md`.

## Method
- Vectorised CFR with alternating updates: one pass carries a value per combo of a range. An
  information set is (decision node, run-out, combo).
- Variants `cfr`, `cfr_plus`, `dcfr` from the `cfr` crate. `dcfr` is the default (BENCHMARKS.md).
- Every turn and river card is dealt (no sampling). Cards that differ only by a renaming of suits
  that both ranges respect are solved once; their values are permuted back.
- River showdowns sweep both ranges in strength order, with card removal by inclusion-exclusion.
- No randomness: the same request gives the same numbers. The seed is recorded only.
- Threads (all cores by default, `threads` to limit): a training pass walks the starting board down
  to every card to come, solves each first card on its own thread (each has its own storage), and
  walks the starting board again. Results come back in card order, so the number of threads changes
  the time and never a bit of the output. A river spot has no card to split and uses one thread.

## Memory
Arithmetic is `f64`. Storage (`precision`):
- `single` (default): `f32`, 8 bytes per action, hand and run-out.
- `compact`: 16 bits per value with one scale per board, about half the memory. Each value is kept
  to within 1/65,000 of the largest on its board; convergence is slower at high iteration counts
  (BENCHMARKS.md).

Only hands that fit a board are stored. `estimate` gives the exact figure before anything is
allocated (an upper bound with card buckets), and `memory_budget_mb` is enforced. Storage is one
block per turn card (starting on the flop), so a later version can keep blocks on disk (issue 76).

## Abstraction (optional, declared)
- `card_buckets`: per street, the most strategy buckets. The hands of a board are ordered by their
  share of the pot against the opponent's starting range over all cards to come, and split into
  groups of similar size that share one strategy; equal hands stay together. Best response is still
  computed hand by hand, so the reported exploitability is against the unabstracted game. This is a
  simple strength bucketing: it does not separate draws from made hands of the same equity.
- `merge_tolerance` (bet sizes): the solved tree has fewer sizes, and the exploitability is measured
  on that tree only.

A result that used either says so in `warnings` and `coverage`.

## Convergence
Exploitability is `((br0 - v0) + (br1 - v1)) / 2` of the average strategies, from an exact best
response, in bb and as a percentage of the starting pot, measured every `batch_size` iterations.
`converged` means the requested `target_exploitability_percent_pot` was met; without a target the
status is `unknown`. The run stops at the first measurement that meets the target.

With rake the game is general-sum: CFR has no convergence guarantee. The same measure still says
how much each side could gain by deviating, and the result carries a warning.

## Values
Chips relative to the start of the spot, the starting pot being the prize: without rake the two
values add up to the pot. Per-action values are computed only when asked for, per combo, against
the opponent's range as it arrives there under the average strategy, and assume average play
afterwards. A combo that meets no opposing hand is left out.

## Verification
- River with a known solution (polarised bettor against a bluff-catcher): bluff and call
  frequencies and values at two bet sizes, and the AKQ game (`tests/analytic.rs`).
- The same spots written as a `cfr::Game` that deals hands and cards one by one, without
  isomorphism or sweep: each player's value and best response match, including with rake
  (`tests/independent.rs`).
- `f32` against `f64` storage (`PreciseSolver`), memory against the estimate, normalisation,
  falling exploitability, determinism and stopping (`tests/invariants.rs`).
- Golden values of a turn spot (`integration-tests/tests/postflop_solve.rs`).

## Limits
- Heads-up only, one effective stack, full run-outs only.
- A flop solve with several sizes and wide ranges needs gigabytes and hours (BENCHMARKS.md).
- No pause, resume or checkpoints: the loop has a stopping hook, jobs are M09.
