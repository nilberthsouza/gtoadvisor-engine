# Simulation roadmap

M00 Foundation, M01 Poker core, M02 Hand evaluation, M03 Equity, M04 Preflop model,
M05 Preflop solver, M06 Postflop model, M07 Postflop solver, M08 Optimization,
M09 Incremental simulation and recovery (mandatory).

Status (2026-12-11): M00 to M03 done; M04 done; M05 next. See `feature-log/FEATURES.md` for evidence.

One milestone at a time. Optimization only after correctness is validated. Checkpoint and
cancellation hooks are designed into M05 and M07; M09 completes pause, resume, recovery and
partial browsing. The frontend never waits for this roadmap.
