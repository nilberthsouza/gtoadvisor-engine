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

## Optimisation (M08, issues 39-42 and 50)

2026-12-13, engine 0.1.0, owner machine (Windows 11, 12 logical cores), release build.
`cargo run --release -p postflop-solver --example compare`; spots as in the M07 table, `dcfr`.
The M07 table was measured on one thread with the earlier code.

Threads (issue 39). Same result, bit for bit, for every count. Flop: As 7d 2c, ranges
99+,ATs+,KQs,AQo+ against 22+,A9s+,KTs+,QJs,AJo+.

| Spot | 1 | 2 | 4 | 8 | 12 threads |
|---|---|---|---|---|---|
| turn, 400 it | 7.05 s | 5.74 s | 3.85 s | 2.70 s | 2.72 s |
| flop (216 MB), 20 it | 20.1 s | 15.2 s | 10.9 s | 6.5 s | 6.9 s |

Storage (issue 40), exploitability in % of pot:

| Spot | Storage | Memory | 100 it | 400 it | Time, 400 it |
|---|---|---|---|---|---|
| river | single | < 0.1 MB | 0.0535 | 0.0042 | 0.05 s |
| river | compact | < 0.1 MB | 0.0713 | 0.0190 | 0.06 s |
| turn | single | 4.9 MB | 0.1822 | 0.0195 | 3.0 s |
| turn | compact | 2.5 MB | 0.1919 | 0.0580 | 4.4 s |

Card buckets (issue 41) on turn and river, 400 iterations:

| Spot | none | 200 | 50 | 10 |
|---|---|---|---|---|
| river, % pot | 0.0042 | 0.043 | 0.121 | 0.886 |
| turn, % pot | 0.0195 | 0.174 | 0.618 | 1.783 |
| turn, memory | 4.9 MB | 2.1 MB | 1.0 MB | 0.2 MB |

A standard flop spot (issue 40): preset `<sizing> srp 100`, As 7d 2c, the wide ranges of the
M07 table, size estimate only (not solved):

| Sizing | single | compact | compact, 200 buckets | compact, 100 buckets |
|---|---|---|---|---|
| small | 3.47 GB | 1.74 GB | 1.50 GB | |
| standard | 12.53 GB | 6.29 GB | 5.40 GB | 2.73 GB |
| large | 4.17 GB | 2.09 GB | 1.80 GB | |

The 6 GB budget is met by `small` and `large` with `compact`, and by `standard` only with `compact`
and card buckets. A machine with 6 GB of RAM has less than that free.

Hotspots (issue 42): the time is in the river showdown sweep and the per-hand vector loops. Two
changes, both inside the M08 timings: showdowns skip hands that do not fit the board, and strategy
normalisation no longer takes a remainder per element. No explicit SIMD: `unsafe` is forbidden and
the loops are left to the compiler. The evaluator is only used to order hands before solving.

## Preflop tree size (issue 50)

`cargo run --release -p game-tree --example preflop_size`, 100 bb.

| Sizes | Players | Nodes | Build time | Memory |
|---|---|---|---|---|
| one, 4 raises | 2 / 3 / 6 | 14 / 153 / 72,798 | < 0.1 s | 9 MB at 6 |
| two + all-in, limps | 2 / 3 / 6 | 82 / 1,300 / 1,243,312 | 1.0 s at 6 | 157 MB at 6 |

About 132 bytes per node. Betting states are cloned only while building and are not kept, so
compact states would save build time, not memory: not done. On the 6 GB machine a tree alone stays
practical up to about 5 million nodes (`max_nodes`); heads-up solving stores far more per node than
the tree, and multiway trees are not solved.
