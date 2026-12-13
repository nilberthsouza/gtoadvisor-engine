# Postflop solver (M07)

Crate `postflop-solver`: heads-up flop, turn and river spots on the tree of `BETTING_MODEL.md`.

## Method
- Vectorised CFR with alternating updates: one pass carries a value per combo of a range. An
  information set is (decision node, run-out, combo).
- Variants `cfr`, `cfr_plus`, `dcfr` from the `cfr` crate. `dcfr` is the default (BENCHMARKS.md).
- Every turn and river card is dealt (no sampling). Cards that differ only by a renaming of suits
  that both ranges respect are solved once; their values are permuted back.
- River showdowns sweep both ranges in strength order, with card removal by inclusion-exclusion.
- No randomness and one thread: the same request gives the same numbers. The seed is recorded only.

## Memory
Regrets and strategy sums are `f32` (8 bytes per action, combo and run-out), arithmetic is `f64`.
`estimate` gives the exact figure before anything is allocated, and the request's
`memory_budget_mb` is enforced. Storage is one block per turn card (starting on the flop), so a
later version can keep blocks on disk (issue 76). Compression and lazy allocation are M08
(issue 40).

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
- Heads-up only, one effective stack, full run-outs only, single-threaded.
- A flop solve with several sizes and wide ranges can need gigabytes and hours.
- No pause, resume or checkpoints: the loop has a stopping hook, jobs are M09.
