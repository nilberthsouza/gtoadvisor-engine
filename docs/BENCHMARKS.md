# Benchmarks

Harness: Criterion, run with `cargo bench -p engine-core` (M00 smoke benchmarks: `rng_next_u64`,
`rng_shuffle_52`). No timing assertions in tests.

Each entry records: date, engine version, machine, configuration, seed, metric with definition and
units, result, comparison source.

| Date | Engine | Machine | Benchmark | Seed | Metric | Result | Source |
|---|---|---|---|---|---|---|---|
| (none yet) | | | | | | | |

## M02 baseline (hand-evaluator)

Run `cargo bench -p hand-evaluator`; benchmark `evaluate_7_cards_x1024` evaluates 1024 random
7-card hands (seed 42) per iteration. Divide the reported time by 1024 for the cost of one hand.
Record the first result in the table above with date, machine and engine version.
