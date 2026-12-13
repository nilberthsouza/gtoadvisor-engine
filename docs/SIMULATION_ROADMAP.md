# Simulation roadmap

M00 Foundation, M01 Poker core, M02 Hand evaluation, M03 Equity, M04 Preflop model,
M05 Preflop solver, M06 Postflop model, M07 Postflop solver, M08 Optimization,
M09 Incremental simulation and recovery (mandatory).

Status (2026-12-13): M00 to M08 done; M09 next. See `feature-log/FEATURES.md` for evidence.

One milestone at a time. Optimization only after correctness is validated. Checkpoint and
cancellation hooks are designed into M05 and M07; M09 completes pause, resume, recovery and
partial browsing. The frontend never waits for this roadmap.

## Memory on weaker machines (steps 1 and 2 done, 3 planned)

Current focus is building the engine; the later steps are recorded so nothing rules them out.

The cost appears when a postflop spot is **solved**, not while the engine is developed: the solver
keeps two numbers per action, hand and board for every iteration. Starting on the flop, nearly all
of it is river boards. With `f32` the `dry_run` estimate (which matches what the solver allocates) is
about 300 MB for one bet size and two raise levels, and over 2 GB for wider sizing.

In order, each step only if the previous one is not enough:

1. **M07 (done):** store regrets and strategy sums as `f32`, keep intermediate math in `f64`, lay the
   data out in one block per turn card, and check a small spot against an all-`f64` run. About
   half the memory.
2. **M08 (done):** 16-bit storage (`precision: compact`), only hands that fit a board are stored,
   and optional card buckets. Figures in `BENCHMARKS.md`.
3. **Weaker machines, only if wanted:** page blocks that are not in use to disk, together with the
   M09 checkpoint format. Much slower, so it must be chosen explicitly and never silently.

Re-solving the river on demand instead of storing it would save more and is much harder; it is not
planned.

