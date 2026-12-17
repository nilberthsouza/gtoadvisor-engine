# gtoadvisor-engine

Poker simulation and solving engine in Rust for GTOAdvisor. Independent of any frontend; talks
JSON (docs/API_CONTRACT.md).

**State:** milestones M00 to M08 are implemented and tested. The engine evaluates hands, computes
equity and solves heads-up preflop (with a stated equity-realisation model after the flop) and
heads-up flop, turn and river spots (docs/POSTFLOP_SOLVER.md). Jobs that can be paused and
resumed (M09) do not exist yet.

| Milestone | Crates | Status |
|---|---|---|
| M00 Foundation | engine-core, api-contract, engine-cli, integration-tests | done |
| M01 Poker core | cards, poker-core | done |
| M02 Hand evaluation | hand-evaluator | done (all 133,784,560 seven-card hands verified) |
| M03 Equity | ranges, equity | done |
| M04 Preflop model | betting-model, game-tree | done and tested (docs/BETTING_MODEL.md) |
| M05 Preflop solver | cfr, preflop-solver | done |
| M06 Postflop model | game-tree | done |
| M07 Postflop solver | postflop-solver | done |
| M08 Optimization | postflop-solver | done (disk paging deferred, issue 76) |
| M09 Recovery | jobs, checkpoints | planned |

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

## Releasing

1. Set the new version in `Cargo.toml` (`[workspace.package]`), update `Cargo.lock` and merge to
   `main`.
2. Tag that commit and push the tag:

   ```
   git tag v<x.y.z>
   git push origin v<x.y.z>
   ```

3. The Release workflow builds `gtoadvisor-engine` for Windows and Linux (x86_64) and attaches a
   `.zip` and a `.tar.gz` to a draft release. Check them, edit the notes and publish the draft on
   GitHub.

Running the workflow by hand from a branch (Actions > Release > Run workflow) only builds: the
archives are kept as workflow artifacts and no release is created.

## Documentation

`docs/`: ARCHITECTURE, MATHEMATICAL_MODEL, RANGES_AND_EQUITY, API_CONTRACT, SIMULATION_ROADMAP,
BENCHMARKS, LEGAL_AND_IP. Milestones in `milestones/`, history in `feature-log/FEATURES.md`.
Equity is not GTO, and a finished run is not a converged solution.
