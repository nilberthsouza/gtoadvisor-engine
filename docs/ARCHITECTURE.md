# Architecture (engine)

| Crate | Responsibility | Depends on |
|---|---|---|
| engine-core | errors, logging, seeded RNG | - |
| cards | rank, suit, card, deck, combo and hand-class indexing | engine-core |
| poker-core | chips, positions, streets, pot, actions, betting state machine | cards |
| hand-evaluator | hand strength | cards |
| ranges | weighted combos, text syntax, card removal | cards |
| equity | exact and Monte Carlo equity (see RANGES_AND_EQUITY.md) | hand-evaluator, ranges |
| betting-model | configurable legal actions, sizing, rake (see BETTING_MODEL.md) | poker-core |
| game-tree | preflop and postflop trees, leaf accounting, run-outs, spot ranges, size estimate, presets | betting-model, ranges, hand-evaluator |
| cfr | game-agnostic regret minimisation | - |
| preflop-solver | class matchups, equity matrix, vectorised CFR | game-tree, cfr, hand-evaluator |
| postflop-solver | CFR over betting tree and run-outs, best response, node extraction | game-tree, cfr, hand-evaluator |
| persistence | jobs, checkpoints, results | api-contract |
| api-contract | request/response types and validation | - |
| engine-cli | transport | all above |

Dependencies point downwards only. Crates are created when their milestone starts. Tests live in
each crate's `tests/`; cross-crate tests go in a dedicated `integration-tests` crate (a root
`tests/` folder is ignored by a virtual Cargo workspace).

## Jobs
Lifecycle: CREATED, VALIDATING, QUEUED, RUNNING, PAUSED, CHECKPOINTED, COMPLETED, CANCELLED,
FAILED. A job owns a directory (request, state, checkpoints, results) written atomically
(temporary file then rename, with checksum). The worker process is detached, so it survives the
frontend closing.

## Determinism
Same request, engine version, seed and thread count must give the same result. Parallel
reductions must be order-independent or the run is single-threaded. The postflop solver splits by
first card and combines in card order, so its results do not depend on the thread count.
