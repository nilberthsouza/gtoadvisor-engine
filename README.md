# gtoadvisor-engine

Poker simulation and solving engine in Rust for GTOAdvisor. Independent of any frontend; talks
JSON (docs/API_CONTRACT.md).

**State:** milestones M00 to M03 are implemented and tested. The engine can rank hands, parse
ranges and compute exact and Monte Carlo equity. It does **not** solve anything yet: the CLI only
answers `capabilities`, and the solvers start at M05 (preflop) and M07 (postflop).

| Milestone | Crates | Status |
|---|---|---|
| M00 Foundation | engine-core, api-contract, engine-cli, integration-tests | done |
| M01 Poker core | cards, poker-core | done |
| M02 Hand evaluation | hand-evaluator | done (all 133,784,560 seven-card hands verified) |
| M03 Equity | ranges, equity | done |
| M04 Preflop model | betting-model, game-tree | done and tested (docs/BETTING_MODEL.md) |
| M05 onward | solvers, optimisation, recovery | planned (issues #16 onward) |

## Build and test

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p hand-evaluator --release -- --ignored   # seven-card enumeration, about 5 s
```

Run the CLI (one JSON request on stdin, NDJSON on stdout):

```
echo '{"schema_version":"1.0","operation":"capabilities"}' | cargo run -q -p engine-cli
```

## Documentation

`docs/`: ARCHITECTURE, MATHEMATICAL_MODEL, RANGES_AND_EQUITY, API_CONTRACT, SIMULATION_ROADMAP,
BENCHMARKS, LEGAL_AND_IP. Milestones in `milestones/`, history in `feature-log/FEATURES.md`.
Equity is not GTO, and a finished run is not a converged solution.
