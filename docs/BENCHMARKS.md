# Benchmarks

Harness: Criterion, run with `cargo bench -p engine-core` (M00 smoke benchmarks: `rng_next_u64`,
`rng_shuffle_52`). No timing assertions in tests.

Each entry records: date, engine version, machine, configuration, seed, metric with definition and
units, result, comparison source.

| Date | Engine | Machine | Benchmark | Seed | Metric | Result | Source |
|---|---|---|---|---|---|---|---|
| 2026-12-11 | 0.1.0 | owner machine, Windows 11, release build | seven_card_category_counts (full enumeration, 133,784,560 hands) | none | wall time of the whole enumeration, including category counting | 4.43 s (about 33 ns per hand) | owner run of `cargo test -p hand-evaluator --release -- --ignored`; counts matched the published ones |

## M02 baseline (hand-evaluator)

Run `cargo bench -p hand-evaluator`; benchmark `evaluate_7_cards_x1024` evaluates 1024 random
7-card hands (seed 42) per iteration. Divide the reported time by 1024 for the cost of one hand.
Record the first result in the table above with date, machine and engine version.

## Postflop CFR variants (M07, issue 32)

2026-12-13, engine 0.1.0, owner machine (Windows 11, 12 logical cores, one thread used), release
build. `cargo run --release -p postflop-solver --example compare`: pot 10 bb, stacks 50 bb, 75%
pot bet and 3x raise, wide button and big blind ranges, board As 7d 2c 9h (turn) plus 3s (river).
No randomness. Metric: exploitability of the average strategy, % of the starting pot.

| Spot | Algorithm | 50 it | 100 it | 200 it | 400 it | Time for 400 it |
|---|---|---|---|---|---|---|
| river | cfr | 1.5758 | 0.8654 | 0.4205 | 0.2092 | 0.04 s |
| river | cfr_plus | 0.4785 | 0.1664 | 0.0668 | 0.0275 | 0.03 s |
| river | dcfr | 0.1959 | 0.0535 | 0.0151 | 0.0042 | 0.03 s |
| turn | cfr | 6.0128 | 2.9319 | 1.5080 | 0.7357 | 6.8 s |
| turn | cfr_plus | 2.1318 | 0.7071 | 0.2484 | 0.0873 | 6.5 s |
| turn | dcfr | 0.6075 | 0.1821 | 0.0574 | 0.0194 | 6.6 s |

Turn storage: 5 MB. Conclusion: `dcfr` is the postflop default.
